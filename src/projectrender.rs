//! Runtime rendering for Project IR v2 documents.
//!
//! The JSON document supplies characters, actions and camera moves. The
//! renderer turns each frame into the same triangle scene consumed by the
//! software/GPU backends; no new Rust stage has to be compiled for a project.

use crate::animation::{self, Clip, Pose};
use crate::character::{self, CharacterSpec};
use crate::film::Beat;
use crate::gltf;
use crate::math::{V, smooth, v};
use crate::project::ProjectDocument;
use crate::render::{self, Cam, Format};
use crate::scene::{self, Face, Scene};
use std::fs;
use std::path::Path;

pub struct ProjectFilm {
    pub doc: ProjectDocument,
    set_faces: Vec<Face>,
    actors: Vec<ImportedActor>,
}

#[derive(Clone)]
struct ImportedActor {
    id: String,
    faces: Vec<Face>,
}

fn import_gltf_faces(
    path: &str,
    target_height: f64,
    col: u32,
    group: u32,
) -> Result<(Vec<Face>, usize), String> {
    let tris = gltf::load_gltf(path)?;
    if tris.is_empty() {
        return Err(format!("glTF '{path}' contains no triangles"));
    }
    let mut min = v(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = v(
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for tri in tris.iter() {
        for p in tri {
            min = v(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = v(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
    }
    let height = max.y - min.y;
    if !height.is_finite() || height <= 1e-9 {
        return Err(format!("glTF '{path}' has no usable height"));
    }
    let scale = target_height / height;
    let cx = (min.x + max.x) * 0.5;
    let cz = (min.z + max.z) * 0.5;
    let faces = tris
        .iter()
        .map(|tri: &[V; 3]| {
            let map = |p: V| {
                v(
                    (p.x - cx) * scale,
                    (p.y - min.y) * scale,
                    (p.z - cz) * scale,
                )
            };
            Face {
                a: map(tri[0]),
                b: map(tri[1]),
                c: map(tri[2]),
                col,
                group,
            }
        })
        .collect::<Vec<_>>();
    let count = faces.len();
    Ok((faces, count))
}

impl ProjectFilm {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("could not read project '{}': {e}", path.display()))?;
        let mut doc = ProjectDocument::from_json(&text)
            .map_err(|e| format!("invalid project '{}': {e}", path.display()))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        for character in doc.characters.iter_mut() {
            if let Some(asset) = character.asset.as_mut() {
                if !Path::new(asset.as_str()).is_absolute() {
                    *asset = base.join(asset.as_str()).to_string_lossy().to_string();
                }
            }
        }
        Self::from_document(doc)
    }

    pub fn from_document(doc: ProjectDocument) -> Result<Self, String> {
        doc.validate()?;
        validate_timeline(&doc)?;
        let mut actors: Vec<ImportedActor> = Vec::new();
        for c in &doc.characters {
            if let Some(asset) = &c.asset {
                let (faces, _) = import_gltf_faces(asset, 1.6, 0xb9bec4, scene::LEAD)
                    .map_err(|e| format!("character '{}': {e}", c.id))?;
                actors.push(ImportedActor {
                    id: c.id.clone(),
                    faces,
                });
            } else {
                preset(&c.preset)?;
            }
        }
        for shot in &doc.shots {
            camera_move(&shot.camera)?;
            for action in &shot.actions {
                clip(&action.clip).ok_or_else(|| {
                    format!(
                        "shot '{}' uses unknown animation clip '{}'",
                        shot.name, action.clip
                    )
                })?;
            }
        }
        Ok(Self {
            doc,
            set_faces: Vec::new(),
            actors,
        })
    }

    /// Import a mesh as a static set piece. It is normalised to a two-metre
    /// tall object on the floor, then emitted as ordinary scene triangles.
    pub fn import_gltf(&mut self, path: &Path) -> Result<usize, String> {
        let Some(path_str) = path.to_str() else {
            return Err(format!("glTF path '{}' is not valid UTF-8", path.display()));
        };
        let (faces, count) = import_gltf_faces(path_str, 2.0, 0x9aa0a6, scene::SET)?;
        self.set_faces = faces;
        Ok(count)
    }

    pub fn total_frames(&self) -> u32 {
        (self.doc.duration_s * self.doc.fps as f64).round() as u32
    }

    pub fn beat(&self, frame: u32) -> Result<Beat, String> {
        let fps = self.doc.fps;
        let seconds = frame as f64 / fps as f64;
        let (index, shot) = self
            .doc
            .shots
            .iter()
            .enumerate()
            .find(|(_, s)| seconds >= s.start_s && seconds < s.end_s)
            .ok_or_else(|| format!("frame {frame} is outside the project shots"))?;
        let local_seconds = seconds - shot.start_s;
        let length = ((shot.end_s - shot.start_s) * fps as f64).round() as u32;
        let local = (local_seconds * fps as f64).floor() as u32;
        Ok(Beat {
            frame,
            shot: index,
            local,
            length,
            fps,
            seconds,
            time: local_seconds,
            u: (local_seconds / (shot.end_s - shot.start_s)).clamp(0.0, 1.0),
            shadows: true,
        })
    }

    pub fn sample(&self, frame: u32, fmt: &Format) -> Result<(Cam, Vec<Face>), String> {
        let mut beat = self.beat(frame)?;
        render::sample_beat(
            &mut beat,
            0,
            false,
            fmt,
            render::MAX_TRIANGLES,
            |scene, beat| self.build_scene(scene, beat),
        )
    }

    fn build_scene(&self, s: &mut Scene, beat: &Beat) {
        s.high = v(120.0, 145.0, 170.0);
        s.low = v(224.0, 216.0, 198.0);
        s.sun = v(0.55, 0.8, 0.35);

        s.group = scene::GROUND;
        s.quad(
            v(-20.0, 0.0, -20.0),
            v(20.0, 0.0, -20.0),
            v(20.0, 0.0, 20.0),
            v(-20.0, 0.0, 20.0),
            0x76634f,
        );
        s.group = scene::SET;
        s.triangles.extend_from_slice(&self.set_faces);
        // A small cafe table and two cups make the built-in cafe document read
        // immediately, while remaining unobtrusive for other project documents.
        s.cuboid(
            Default::default(),
            v(0.0, 0.72, 0.15),
            v(2.4, 0.10, 1.0),
            0x6b442c,
        );
        for x in [-0.95, 0.95] {
            for z in [-0.25, 0.55] {
                s.tube(v(x, 0.0, z), v(x, 0.68, z), 0.055, 0.055, 0x513521, 8, 1.0);
            }
        }
        for x in [-0.55, 0.55] {
            s.tube(
                v(x, 0.78, 0.15),
                v(x, 0.92, 0.15),
                0.09,
                0.08,
                0xf1e4cf,
                12,
                1.0,
            );
        }

        s.group = scene::LEAD;
        let count = self.doc.characters.len();
        for (index, definition) in self.doc.characters.iter().enumerate() {
            let x = (index as f64 - (count.saturating_sub(1)) as f64 * 0.5) * 1.45;
            let root = v(x, 0.0, 0.0);
            let shot = &self.doc.shots[beat.shot];
            let action = shot.actions.iter().find(|a| {
                a.character == definition.id && beat.seconds >= a.start_s && beat.seconds < a.end_s
            });
            if let Some(actor) = self.actors.iter().find(|a| a.id == definition.id) {
                let intensity = if action.is_some() { 0.045 } else { 0.015 };
                let bob = intensity * beat.time.sin();
                let faces = actor.faces.iter().map(|f| Face {
                    a: f.a + root + v(0.0, bob, 0.0),
                    b: f.b + root + v(0.0, bob, 0.0),
                    c: f.c + root + v(0.0, bob, 0.0),
                    col: f.col,
                    group: f.group,
                });
                s.group = scene::LEAD;
                s.triangles.extend(faces);
                continue;
            }
            let spec = match preset(&definition.preset) {
                Ok(spec) => spec,
                Err(_) => continue,
            };
            let phase = index as f64 * 1.7 + self.doc.seed as f64 * 0.00001;
            let pose = action.map_or_else(
                || animation::sample(Clip::Idle, beat.time, phase),
                |a| {
                    let clip = clip(&a.clip).unwrap_or(Clip::Idle);
                    let t = beat.seconds - a.start_s;
                    let remaining = a.end_s - beat.seconds;
                    let mut p = animation::sample(clip, t, phase);
                    if t < 0.25 {
                        p = Pose::neutral().blend(&p, t / 0.25);
                    }
                    if remaining < 0.25 {
                        p = p.blend(&Pose::neutral(), 1.0 - remaining / 0.25);
                    }
                    p
                },
            );
            character::draw(s, &spec, root, 0.0, &pose, beat.seconds);
        }

        let shot = &self.doc.shots[beat.shot];
        let mut look = v(0.0, 1.0, 0.0);
        let u = smooth(0.0, 1.0, beat.u);
        let eye = match camera_move(&shot.camera).unwrap_or(CameraMove::Static) {
            CameraMove::Static => v(0.0, 1.55, 4.8),
            CameraMove::Push => v(0.0, 1.55, 6.0 - 2.3 * u),
            CameraMove::PanLeft => {
                look.x = -0.8 + 1.6 * u;
                v(-1.8 + 3.6 * u, 1.55, 4.8)
            }
            CameraMove::PanRight => {
                look.x = 0.8 - 1.6 * u;
                v(1.8 - 3.6 * u, 1.55, 4.8)
            }
            CameraMove::TiltUp => {
                look.y = 0.6 + 1.3 * u;
                v(0.0, 1.55, 4.8)
            }
            CameraMove::TiltDown => {
                look.y = 1.8 - 1.3 * u;
                v(0.0, 1.55, 4.8)
            }
            CameraMove::Orbit => {
                let angle = -0.7 + 1.4 * u;
                v(4.8 * angle.sin(), 1.55, 4.8 * angle.cos())
            }
        };
        s.camera(eye, look, shot.lens_mm);
    }
}

#[derive(Clone, Copy)]
enum CameraMove {
    Static,
    Push,
    PanLeft,
    PanRight,
    TiltUp,
    TiltDown,
    Orbit,
}

fn camera_move(label: &str) -> Result<CameraMove, String> {
    let key = label.trim().to_ascii_lowercase().replace('-', "_");
    match key.as_str() {
        "static" | "still" | "wide" | "close" => Ok(CameraMove::Static),
        "push" | "push_in" | "dolly_in" | "dolly_push" => Ok(CameraMove::Push),
        "pan_left" => Ok(CameraMove::PanLeft),
        "pan_right" => Ok(CameraMove::PanRight),
        "tilt_up" => Ok(CameraMove::TiltUp),
        "tilt_down" => Ok(CameraMove::TiltDown),
        "orbit" => Ok(CameraMove::Orbit),
        _ => Err(format!("unknown camera move '{label}'")),
    }
}

fn clip(label: &str) -> Option<Clip> {
    let key = label.trim().to_ascii_lowercase().replace('-', "_");
    match key.as_str() {
        "idle" => Some(Clip::Idle),
        "listen" => Some(Clip::Idle),
        "walk" => Some(Clip::Walk),
        "carry" => Some(Clip::Carry),
        "wave" => Some(Clip::Wave),
        "talk" => Some(Clip::Talk),
        "point" => Some(Clip::Point),
        "sit_talk" | "sittalk" => Some(Clip::SitTalk),
        "reach" => Some(Clip::Reach),
        "drink" => Some(Clip::Drink),
        "angry_point" => Some(Clip::AngryPoint),
        "laugh" => Some(Clip::Laugh),
        _ => None,
    }
}

fn preset(name: &str) -> Result<CharacterSpec, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "marco" => Ok(CharacterSpec::marco()),
        "luca" => Ok(CharacterSpec::luca()),
        "sofia" => Ok(CharacterSpec::sofia()),
        "nino" => Ok(CharacterSpec::nino()),
        "micio" => Ok(CharacterSpec::micio()),
        other => Err(format!(
            "unknown character preset '{other}' (marco, luca, sofia, nino, micio)"
        )),
    }
}

fn validate_timeline(doc: &ProjectDocument) -> Result<(), String> {
    let eps = 0.01;
    let mut cursor = 0.0;
    for shot in &doc.shots {
        if (shot.start_s - cursor).abs() > eps {
            return Err(format!(
                "shot '{}' must start at {cursor:.2}s to keep a continuous timeline",
                shot.name
            ));
        }
        cursor = shot.end_s;
    }
    if (cursor - doc.duration_s).abs() > eps {
        return Err(format!(
            "shots end at {cursor:.2}s, project duration is {:.2}s",
            doc.duration_s
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cafe_document_renders_real_geometry() {
        let film = ProjectFilm::from_document(ProjectDocument::cafe_sketch()).unwrap();
        assert_eq!(film.total_frames(), 600);
        let fmt = Format { w: 320, h: 180 };
        for frame in [0, 150, 330, 450, 599] {
            let (_cam, faces) = film.sample(frame, &fmt).unwrap();
            assert!(faces.len() > 500, "frame {frame}: {} faces", faces.len());
        }
        assert!(film.sample(600, &fmt).is_err());
    }

    #[test]
    fn clip_and_camera_aliases_are_accepted() {
        assert_eq!(clip("sit-talk"), Some(Clip::SitTalk));
        assert!(clip("does-not-exist").is_none());
        assert!(camera_move("push-in").is_ok());
        assert!(camera_move("teleport").is_err());
    }

    #[test]
    fn imported_mesh_is_normalised_onto_the_floor() {
        let mut film = ProjectFilm::from_document(ProjectDocument::cafe_sketch()).unwrap();
        let source = Path::new("tests/fixtures/cube.glb");
        if source.exists() {
            let count = film.import_gltf(source).unwrap();
            assert_eq!(count, 12);
            let min_y = film
                .set_faces
                .iter()
                .flat_map(|f| [f.a.y, f.b.y, f.c.y])
                .fold(f64::INFINITY, f64::min);
            assert!(min_y.abs() < 1e-9);
        }
    }

    #[test]
    fn imported_actor_renders_from_the_project_document() {
        let mut doc = ProjectDocument::cafe_sketch();
        doc.characters[0].asset = Some("fixtures/triangle.gltf".to_string());
        doc.characters[0].preset = "gltf".to_string();
        let film = ProjectFilm::from_document(doc).unwrap();
        let fmt = Format { w: 320, h: 180 };
        let (_cam, faces) = film.sample(60, &fmt).unwrap();
        assert!(faces.iter().any(|f| f.group == scene::LEAD));
    }
}
