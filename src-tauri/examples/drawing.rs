//! Draws files that hold code of a drawing and leaves `<file>.png` beside each. Without
//! files, checks that a small one of its own works.
#[cfg(target_os = "macos")]
const SAMPLE: &str = r##"<svg viewBox="0 0 680 120"><line id="a" x1="40" y1="60" x2="40" y2="60" class="arr" marker-end="url(#arrow)"/></svg>
<script>let n=0;const step=()=>{document.getElementById('a').setAttribute('x2',40+(n+=40));n<600?requestAnimationFrame(step):document.body.style.paddingBottom='300px'};step()</script>"##;
#[cfg(target_os = "macos")]
#[path = "../src/drawing.rs"]
mod drawing;

#[cfg(not(target_os = "macos"))]
fn main() {}
#[cfg(target_os = "macos")]
fn main() {
    use std::{path::PathBuf, process::exit, time::Instant};
    std::thread::spawn(|| {
        let run = tokio::runtime::Runtime::new().unwrap();
        run.block_on(async {
            let mut files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
            let own = tempfile::tempdir().unwrap();
            let check = files.is_empty();
            if check {
                files.push(own.path().join("sample.txt"));
                std::fs::write(&files[0], SAMPLE).unwrap()
            }
            for file in files {
                let drawing = drawing::Drawing {
                    id: String::new(),
                    title: String::new(),
                    code: std::fs::read_to_string(&file).unwrap(),
                };
                let start = Instant::now();
                let out = file.with_extension("png");
                match drawing::draw(&drawing, &out).await {
                    Ok(()) if check => {
                        let data = std::fs::read(&out).unwrap();
                        let size = |at: usize| {
                            u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as f64
                        };
                        // The page only gets this high once its animation has run.
                        let ratio = size(20) / size(16);
                        println!("Drawing: height/width={ratio:.2}");
                        if !(0.6..0.65).contains(&ratio) {
                            exit(2)
                        }
                    }
                    Ok(()) => println!("{} {:.1?}", out.display(), start.elapsed()),
                    Err(e) => {
                        eprintln!("{}: {e:#}", file.display());
                        exit(1)
                    }
                }
            }
            exit(0)
        })
    });
    tauri::Builder::default()
        .setup(|app| {
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap()
        .run(|_, _| {})
}
