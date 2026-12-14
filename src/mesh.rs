//! OBJ props: load a mesh exported by Sculta (or any tool) and drop it into a scene.
use crate::math::*;
use crate::scene::Scene;
use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex, OnceLock};

pub type Tris = Arc<Vec<[V; 3]>>;

fn cache() -> &'static Mutex<HashMap<String, Result<Tris, String>>> {
    static C: OnceLock<Mutex<HashMap<String, Result<Tris, String>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn warned() -> &'static Mutex<std::collections::HashSet<String>> {
    static W: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    W.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

/// Parse `v` and `f` lines (quads and n-gons are fan-triangulated). Cached per path,
/// including failures, so a missing prop costs one read per run, not one per frame.
pub fn load_obj(path: &str) -> Result<Tris, String> {
    if let Some(r) = cache().lock().unwrap().get(path) {
        return r.clone();
    }
    let result = load_obj_uncached(path);
    cache()
        .lock()
        .unwrap()
        .insert(path.to_string(), result.clone());
    result
}

fn load_obj_uncached(path: &str) -> Result<Tris, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut vs: Vec<V> = Vec::new();
    let mut out: Vec<[V; 3]> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => {
                let n: Vec<f64> = it.take(3).filter_map(|s| s.parse().ok()).collect();
                if n.len() == 3 {
                    vs.push(v(n[0], n[1], n[2]));
                }
            }
            Some("f") => {
                let idx: Vec<usize> = it
                    .filter_map(|s| {
                        let i: i64 = s.split('/').next()?.parse().ok()?;
                        Some(if i < 0 {
                            (vs.len() as i64 + i) as usize
                        } else {
                            (i - 1) as usize
                        })
                    })
                    .collect();
                for k in 2..idx.len() {
                    if let (Some(&a), Some(&b), Some(&c)) =
                        (vs.get(idx[0]), vs.get(idx[k - 1]), vs.get(idx[k]))
                    {
                        out.push([a, b, c]);
                    }
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        return Err(format!("{path}: no triangles found"));
    }
    Ok(Arc::new(out))
}

/// Count triangles in OBJ text. `f` lines are fan-triangulated like `load_obj`,
/// so a quad counts 2 and a triangle counts 1. Indices are not validated.
pub fn count_obj_triangles(text: &str) -> usize {
    let mut n = 0usize;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if it.next() == Some("f") {
            let k = it.count();
            if k > 2 {
                n += k - 2;
            }
        }
    }
    n
}

/// Triangle count of the OBJ file at `path`, for asset-build budget checks.
pub fn triangle_count(path: &str) -> Result<usize, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    Ok(count_obj_triangles(&text))
}

impl Scene {
    /// Place an OBJ mesh. `p` position, `scale` per axis, `r` rotation (use rx(-PI/2.0) if the
    /// mesh was authored Z-up and lies on its side). Missing file => magenta placeholder box.
    pub fn mesh(&mut self, t: Frame, path: &str, p: V, scale: V, col: u32, r: Basis) {
        match load_obj(path) {
            Ok(tris) => {
                let f = t.at(p, r);
                for [a, b, c] in tris.iter() {
                    self.tri(
                        f.apply(a.times(scale)),
                        f.apply(b.times(scale)),
                        f.apply(c.times(scale)),
                        col,
                    );
                }
            }
            Err(e) => {
                if warned().lock().unwrap().insert(path.to_string()) {
                    eprintln!("mesh: {e}");
                }
                self.cuboid(t, p, v(1.0, 1.0, 1.0), 0xff00ff);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_triangles_and_quads_like_the_loader() {
        let obj = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nf 1 2 3\nf 1/1 2/2 4/3 3/4\n";
        assert_eq!(count_obj_triangles(obj), 3);
    }

    #[test]
    fn counts_zero_without_faces() {
        assert_eq!(count_obj_triangles("v 0 0 0\n# f 1 2 3\n"), 0);
    }

    #[test]
    fn load_obj_caches_failures() {
        let p = "/nonexistent-er0s-motion-guide-test/missing.obj";
        let a = load_obj(p).unwrap_err();
        let b = load_obj(p).unwrap_err();
        assert_eq!(a, b);
        assert!(a.contains("missing.obj"), "{a}");
    }
}
