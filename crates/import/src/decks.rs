//! Slide decks from PowerPoint, Keynote, LibreOffice and PDF files.
//!
//! [`as_pictures`] keeps the exact look: every page becomes a picture. PDF
//! pages are drawn here; other decks are first turned into a PDF by the
//! program that knows them best, if this computer has one (PowerPoint,
//! Keynote or LibreOffice). [`as_slides`] makes ordinary Lucerna slides
//! from a `.pptx` instead, to change the words and pictures afterwards; it
//! needs no other program, but fine details of the look can differ.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use lucerna_core::{Element, ElementKind, Item, Picture, PictureFit, Rect, Slide};

use crate::{name_of, powerpoint};

pub use powerpoint::as_slides;

/// The longest side of a page's picture, in pixels.
const PAGE_WIDTH: f32 = 1920.0;
const PAGE_HEIGHT: f32 = 1080.0;

/// How long another program may take for one deck.
const PATIENCE: Duration = Duration::from_secs(180);

/// Whether `path` is a slide deck this module reads.
pub fn is_deck(path: &Path) -> bool {
    matches!(
        crate::extension(path).as_str(),
        "pdf" | "pptx" | "ppt" | "ppsx" | "pps" | "potx" | "odp" | "key"
    )
}

/// Makes a presentation with one picture per page of the deck at `path`.
/// The pictures go into `folder`, which is made if needed.
pub fn as_pictures(path: &Path, folder: &Path) -> Result<Item, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let (pdf, notes) = if crate::extension(path) == "pdf" {
        (std::fs::read(path).map_err(|e| e.to_string())?, Vec::new())
    } else {
        let pdf = convert(path, folder)?;
        let bytes = std::fs::read(&pdf).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&pdf);
        (bytes?, powerpoint::notes(path).unwrap_or_default())
    };
    let pages = draw(pdf, folder)?;
    // Notes only when they surely belong to the pages.
    let notes = if notes.len() == pages.len() {
        notes
    } else {
        vec![String::new(); pages.len()]
    };
    let slides = pages
        .iter()
        .zip(notes)
        .enumerate()
        .map(|(i, (page, notes))| {
            let mut picture = Picture::new(page.to_string_lossy());
            picture.fit = PictureFit::Fit;
            let mut slide = Slide::text(i as u64 + 1, "");
            slide.elements = vec![Element::new(ElementKind::Picture(picture), Rect::FULL)];
            slide.stage_notes = notes;
            slide
        })
        .collect();
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Slides".into());
    Ok(Item::new(1, name, slides))
}

/// Draws every page of a PDF into `folder`, a few at a time.
fn draw(pdf: Vec<u8>, folder: &Path) -> Result<Vec<PathBuf>, String> {
    use hayro::{
        PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
        hayro_syntax::Pdf, vello_cpu::color::palette::css::WHITE,
    };
    let pdf = Pdf::new(pdf).map_err(|_| {
        "the PDF can't be opened. It may be damaged or locked with a password".to_string()
    })?;
    let count = pdf.pages().len();
    if count == 0 {
        return Err("the PDF has no pages".into());
    }
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get().div_ceil(2))
        .min(count);
    let work = || -> Result<Vec<(usize, PathBuf)>, String> {
        let cache = RenderCache::new();
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(page) = pdf.pages().get(index) else {
                return Ok(done);
            };
            let (width, height) = page.render_dimensions();
            if !(width > 0.0 && height > 0.0) {
                return Err(format!("page {} has no size", index + 1));
            }
            let scale = (PAGE_WIDTH / width).min(PAGE_HEIGHT / height);
            let picture = hayro::render(
                page,
                &cache,
                &InterpreterSettings::default(),
                &RenderSettings::default(),
                &PixmapSettings {
                    x_scale: scale,
                    y_scale: scale,
                    bg_color: WHITE,
                },
            );
            let png = picture.into_png().map_err(|e| e.to_string())?;
            let path = folder.join(format!("Slide {:03}.png", index + 1));
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            done.push((index, path));
        }
    };
    let mut pages = Vec::new();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        for worker in workers {
            pages.extend(
                worker
                    .join()
                    .map_err(|_| "a page of the PDF can't be drawn".to_string())??,
            );
        }
        Ok::<(), String>(())
    })?;
    pages.sort();
    Ok(pages.into_iter().map(|(_, path)| path).collect())
}

/// Turns a deck into a PDF in `folder` with whichever program is there.
fn convert(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
    let keynote = crate::extension(&path) == "key";
    let mut why = None;
    if cfg!(windows) && !keynote {
        match with_powerpoint(&path, &folder) {
            Ok(pdf) => return Ok(pdf),
            Err(error) => why = Some(error),
        }
    }
    if cfg!(target_os = "macos") && keynote {
        match with_keynote(&path, &folder) {
            Ok(pdf) => return Ok(pdf),
            Err(error) => why = Some(error),
        }
    }
    if let Some(office) = libreoffice() {
        return with_libreoffice(&office, &path, &folder);
    }
    if let Some(why) = why.filter(|w| !w.is_empty()) {
        return Err(why);
    }
    Err(if keynote {
        "Keynote files need Keynote or LibreOffice on this computer. In Keynote you can also \
         choose File, Export To, PDF, and import that"
            .into()
    } else {
        "making pictures of it needs PowerPoint or LibreOffice on this computer. You can also \
         save it as a PDF and import that, or import it as slides to edit"
            .into()
    })
}

/// Where LibreOffice is, if it is installed.
fn libreoffice() -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(folder) = std::env::var_os(variable) {
                places.push(PathBuf::from(folder).join("LibreOffice/program/soffice.exe"));
            }
        }
    } else if cfg!(target_os = "macos") {
        places.push("/Applications/LibreOffice.app/Contents/MacOS/soffice".into());
    } else if let Some(path) = std::env::var_os("PATH") {
        for folder in std::env::split_paths(&path) {
            places.push(folder.join("soffice"));
            places.push(folder.join("libreoffice"));
        }
    }
    places.into_iter().find(|p| p.is_file())
}

fn with_libreoffice(office: &Path, path: &Path, folder: &Path) -> Result<PathBuf, String> {
    // Its own settings folder, so it works while LibreOffice is open.
    let profile = std::env::temp_dir().join(format!("lucerna-office-{}", std::process::id()));
    let address = profile
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    let mut command = Command::new(office);
    command
        .arg(format!(
            "-env:UserInstallation=file:///{}",
            address.trim_start_matches('/')
        ))
        .args([
            "--headless",
            "--norestore",
            "--convert-to",
            "pdf",
            "--outdir",
        ])
        .arg(folder)
        .arg(path);
    let ran = run(command, "LibreOffice");
    let _ = std::fs::remove_dir_all(&profile);
    ran?;
    let stem = path.file_stem().unwrap_or_default();
    let pdf = folder.join(stem).with_extension("pdf");
    // `with_extension` would cut a name such as "Week 1.2" short.
    let whole = folder.join(format!("{}.pdf", stem.to_string_lossy()));
    [whole, pdf]
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| format!("LibreOffice could not open {}", name_of(path)))
}

/// Asks PowerPoint through Windows' own scripting. The names travel as
/// environment variables, so nothing in them can run as a command. A
/// PowerPoint that was already open stays open.
fn with_powerpoint(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        if (-not (Test-Path 'Registry::HKEY_CLASSES_ROOT\\PowerPoint.Application')) { exit 9 }; \
        $app = New-Object -ComObject PowerPoint.Application; \
        try { $deck = $app.Presentations.Open($env:LUCERNA_DECK, -1, 0, 0); \
        try { $deck.SaveAs($env:LUCERNA_PDF, 32) } finally { $deck.Close() } } \
        finally { if ($app.Presentations.Count -eq 0) { $app.Quit() } }";
    let pdf = folder.join("lucerna-pages.pdf");
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("LUCERNA_DECK", path)
        .env("LUCERNA_PDF", &pdf);
    match run(command, "PowerPoint") {
        Ok(()) if pdf.is_file() => Ok(pdf),
        // Not installed is no error of its own: LibreOffice may be.
        Err(why) if why.ends_with("(9)") => Err(String::new()),
        Ok(()) => Err("PowerPoint could not save the pages".into()),
        Err(why) => Err(why),
    }
}

fn with_keynote(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    const SCRIPT: &str = "on run argv\n\
        set deckFile to POSIX file (item 1 of argv)\n\
        set pdfFile to POSIX file (item 2 of argv)\n\
        tell application \"Keynote\"\n\
        set deck to open deckFile\n\
        export deck to pdfFile as PDF\n\
        close deck saving no\n\
        end tell\nend run";
    let pdf = folder.join("lucerna-pages.pdf");
    let mut command = Command::new("osascript");
    command.args(["-e", SCRIPT]).arg(path).arg(&pdf);
    run(command, "Keynote")?;
    if pdf.is_file() {
        Ok(pdf)
    } else {
        Err("Keynote could not save the pages".into())
    }
}

/// Runs a program without a window and waits for it, but not forever.
fn run(mut command: Command, program: &str) -> Result<(), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("{program} could not be started: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(format!(
                    "{program} could not open it ({})",
                    status.code().unwrap_or(-1)
                ));
            }
            Ok(None) if started.elapsed() > PATIENCE => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} took too long to open it"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => return Err(error.to_string()),
        }
    }
}
