# Prompt for your coding assistant

Open this folder in your assistant, allow it to edit files and run commands, and paste:

```text
Read README.md, WORKFLOW.md, src/films/starter.rs, src/scene.rs and src/anim.rs.
Run: cargo run --release -- --check. If ffmpeg is missing, tell me what to install.
Do not change src/ except inside src/films/.

Create a film with: cargo run --release -- --new my-film
Edit only src/films/my_film.rs. Block the shots with simple shapes, and use
Prop and Track from src/anim.rs for moving props. Prioritise framing, scale,
movement and cut timing. Plan cuts in whole frames at 24 fps.

Then run: cargo run --release -- my-film --info, preview a shot with --shot 1,
and export the whole film (or `--pack` for an AI-reference zip with prompt.txt and scene-facts.json). Look at both sides of every cut in the MP4 and fix
unclear staging. Give me the MP4 path, the shot list, the replay command and
the renderer, adapter and encoder recorded in the JSON next to the MP4.
Keep everything local and stop before any AI video generation.
Ask once, up front, for style, own materials (audio, photos, subtitles) and whether to storyboard first with --stills.

My brief and shot list go here.
```
