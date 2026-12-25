//! The whole app without a window: every page is laid out, and `screenshots` draws them.

use super::*;
use eayui_core::headless::{HeadlessRenderer, save_png};
use eayui_core::text::TextEngine;
use eayui_core::{AccessRole, TestHarness};

const W: u32 = 1280;

/// Waits for the background jobs of `app` to end.
fn settle(app: &SweepApp) {
    for _ in 0..6000 {
        if app.worker.is_idle() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("jobs still running");
}

/// A folder with `big/f.bin` and `note.txt`, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sweep-ui-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("big")).unwrap();
        std::fs::write(dir.join("big/f.bin"), vec![1u8; 300_000]).unwrap();
        std::fs::write(dir.join("note.txt"), vec![1u8; 9_000]).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn drop_on(ui: &mut TestHarness<SweepApp>, path: PathBuf) {
    ui.drop_file(DroppedFile::from_path_raw(path), 600.0, 400.0);
    settle(ui.app());
    ui.render();
}

#[test]
fn dropped_folders_are_scanned() {
    let f = Folder::new();
    let mut ui = TestHarness::new(SweepApp::new());
    drop_on(&mut ui, f.0.join("big"));
    assert_eq!(ui.app().root, f.0.join("big"));
    // Of a file, its folder.
    drop_on(&mut ui, f.0.join("note.txt"));
    assert_eq!(ui.app().root, f.0);
    assert_eq!(ui.app().roots[0], f.0);
    assert!(ui.app().worker.has_result(&f.0));

    // A row of the Explorer let go over the window itself changes nothing.
    ui.app_mut().on_action(ACT_PAGE_BASE + PAGE_EXPLORER as u64);
    ui.render();
    settle(ui.app());
    ui.render();
    drop_on(&mut ui, f.0.join("big"));
    assert_eq!(ui.app().root, f.0);
}

#[test]
fn a_big_file_on_the_overview_opens_in_the_explorer() {
    let f = Folder::new();
    let mut app = SweepApp::new();
    app.open(f.0.clone());
    settle(&app);
    let at = |app: &SweepApp, name: &str| {
        app.with_report(|r| r.children.iter().position(|c| c.path.ends_with(name)))
            .flatten()
            .unwrap() as u64
    };
    let note = at(&app, "note.txt");
    app.on_action(ACT_DRILL_BASE + note);
    assert_eq!(app.page, PAGE_EXPLORER);
    assert_eq!(app.explorer_selected, Some(f.0.join("note.txt")));
    let big = at(&app, "big");
    app.on_action(ACT_DRILL_BASE + big);
    assert_eq!(app.root, f.0.join("big"));
    settle(&app);
}

#[test]
fn the_explorer_copies_files_and_paths() {
    let f = Folder::new();
    let note = f.0.join("note.txt");
    let mut ui = TestHarness::new(SweepApp::new());
    let handle = ui.handle();
    ui.app_mut().on_start(handle);
    ui.app_mut().open(f.0.clone());
    ui.app_mut().show_in_explorer(note.clone());
    settle(ui.app());
    ui.render();
    settle(ui.app());
    ui.render();
    assert!(ui.click("Copy path"));
    let text = ClipboardData::Text(note.display().to_string());
    assert_eq!(ui.clipboard_content().map(|c| c.data), Some(text));
    assert!(ui.click("Copy"));
    let file = ClipboardData::Files(vec![note]);
    assert_eq!(ui.clipboard_content().map(|c| c.data), Some(file));
}

#[test]
fn a_chosen_theme_wins_over_the_system() {
    let mut app = SweepApp::new();
    app.on_system_theme(false);
    assert!(!app.dark_mode);
    app.on_action(ACT_THEME_TOGGLE);
    assert!(app.dark_mode);
    app.on_system_theme(false);
    assert!(app.dark_mode, "stays as chosen");
    app.on_action(ACT_THEME_BASE);
    assert!(!app.dark_mode, "back to the system");
}

#[test]
fn a_confirmation_says_what_will_be_removed() {
    let mut ui = TestHarness::new(SweepApp::new());
    ui.app_mut().empty_trash_open = true;
    ui.render();
    let dialog = ui.find_by_role(AccessRole::AlertDialog)[0];
    let text = ui.arena().nodes[dialog].children[1];
    let height = ui.node_bounds(text).unwrap().height;
    assert!(height > 20.0, "the text has room: {height}");
}

#[test]
fn a_background_is_chosen_in_the_preferences() {
    let mut ui = TestHarness::with_size(SweepApp::new(), 1280.0, 900.0);
    ui.app_mut().on_action(ACT_PAGE_BASE + PAGE_PREFS as u64);
    ui.render();
    assert!(ui.click("Ocean"));
    assert_eq!(ui.app().prefs.background, Background::Ocean);
    assert!(ui.find_by_label("Edge shine").is_some());
    ui.app_mut().on_drag(msg(ACT_GLASS_SHINE), 0.52, 0.5);
    assert_eq!(ui.app().prefs.glass_shine, 50, "in steps of 5");
    ui.app_mut().on_drag(msg(ACT_GLASS_TRANSPARENCY), 1.7, 0.5);
    assert_eq!(ui.app().prefs.glass_transparency, 100);
    ui.app_mut().on_action(ACT_GLASS_BLUR_BASE + 2);
    assert_eq!(ui.app().prefs.glass_blur, GlassBlur::Frosted);
    ui.app_mut().on_action(ACT_GLASS_TOGGLE);
    assert!(!ui.app().prefs.glass);
    ui.render();
    assert!(ui.find_by_label("Edge shine").is_none());
}

#[test]
#[cfg(target_os = "macos")]
fn the_access_banner_can_be_hidden() {
    use std::os::unix::fs::PermissionsExt;
    let f = Folder::new();
    let chmod = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(f.0.join("big"), mode).unwrap();
    };
    chmod(0o000);
    let mut ui = TestHarness::new(SweepApp::new());
    drop_on(&mut ui, f.0.clone());
    chmod(0o755);
    // Not there at all when the tests run with Full Disk Access.
    let shown = ui.find_by_label("Don't show again").is_some();
    assert_eq!(shown, !crate::full_disk_access());
    ui.app_mut().on_action(ACT_FDA_HIDE);
    assert!(ui.app().prefs.hide_access_banner);
    ui.render();
    assert!(ui.find_by_label("Don't show again").is_none());
}

#[test]
fn the_sidebar_scrolls_in_a_low_window() {
    const HEIGHT: f32 = 420.0;
    let mut ui = TestHarness::with_size(SweepApp::new(), 1000.0, HEIGHT);
    ui.render();
    let bottom = |ui: &TestHarness<SweepApp>, label: &str| {
        let b = ui.node_bounds(ui.find_by_label(label).unwrap()).unwrap();
        b.y + b.height
    };
    assert!(bottom(&ui, "Updates") <= HEIGHT, "the footer stays in view");
    assert!(bottom(&ui, "Choose folder…") > HEIGHT);
    for _ in 0..40 {
        ui.scroll(100.0, 200.0, 0.0, -100.0);
        ui.advance(0.1);
        ui.render();
    }
    assert!(bottom(&ui, "Choose folder…") <= bottom(&ui, "Updates"));
}

#[test]
fn the_scrollbar_grows_under_the_pointer_and_moves_nothing() {
    let mut ui = TestHarness::with_size(SweepApp::new(), 1000.0, 420.0);
    ui.render();
    // How much of the scroller is cut off, and where an entry ends.
    let state = |ui: &TestHarness<SweepApp>| {
        let menu = ui
            .arena()
            .nodes
            .iter()
            .find(|n| n.style.scroll_id == Some(0x5357_4545_5003))
            .unwrap();
        let entry = ui.find_by_label("Overview").unwrap();
        let entry = ui.node_bounds(entry).unwrap();
        let bounds = menu.computed_bounds;
        let edge = bounds.x + bounds.width;
        let seen = menu.clip_rect.map_or(edge, |c| c.x + c.width);
        (edge - seen, seen, entry.x + entry.width)
    };
    let (cut, edge, entry) = state(&ui);
    assert!(cut > 5.0, "thin: {cut}");
    ui.arena_mut().hovered_scrollbar = Some(0x5357_4545_5003);
    for _ in 0..30 {
        ui.advance(0.05);
        ui.render();
    }
    let (cut, _, entry_after) = state(&ui);
    assert!(cut < 0.5, "full width: {cut}, edge {edge}");
    assert_eq!(entry, entry_after);
}

/// The window as pixels. `hovering`: files are held over it.
pub fn draw(
    app: &mut SweepApp,
    gpu: &mut HeadlessRenderer,
    text: &mut TextEngine,
    hovering: bool,
) -> Vec<u8> {
    let theme = app.theme;
    let mut arena = UiArena::default();
    let mut pixels = Vec::new();
    // A few frames, so sizes known only after a layout and entry animations are in place.
    for _ in 0..4 {
        for _ in 0..40 {
            arena.step_animations(0.05);
        }
        arena.clear();
        arena.motion = theme.motion;
        arena.files_hovering = hovering;
        app.on_frame(&mut arena, &theme);
        // The first frame of the Explorer starts the file list.
        settle(app);
        let node = app.view(&mut arena, &theme);
        pixels = gpu
            .render_scene(&mut arena, text, node, theme.colors.canvas)
            .unwrap();
    }
    pixels
}

/// Draws every page of a scan of `SWEEP_SHOT_ROOT` into `SWEEP_SHOT_OUT`:
/// `SWEEP_SHOT_ROOT=~/Developer SWEEP_SHOT_OUT=/tmp/shots cargo test -p sweep-desktop screenshots -- --ignored`
fn screenshots(name: &str, h: u32, dark: bool, collapsed: bool) {
    let var = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_else(|| panic!("set {k}")));
    let (root, out) = (var("SWEEP_SHOT_ROOT"), var("SWEEP_SHOT_OUT"));
    let mut app = SweepApp::new();
    app.open(root);
    settle(&app);
    app.dark_mode = dark;
    app.theme = brand_theme(dark);
    app.sidebar_collapsed = collapsed;
    let mut gpu = HeadlessRenderer::new(W, h, 1.0).unwrap();
    let mut text = TextEngine::new();
    for scan in [ACT_REPOS_SCAN, ACT_APPS_SCAN, ACT_CLUTTER_SCAN] {
        app.on_action(scan);
    }
    // The last two are not pages: files held over the window, and the search.
    for page in 0..PAGE_COUNT + 2 {
        if page < PAGE_COUNT {
            app.on_action(ACT_PAGE_BASE + page as u64);
        } else if page > PAGE_COUNT {
            app.on_action(ACT_PALETTE_OPEN);
        }
        if page == PAGE_EXPLORER {
            app.explorer_selected = app.with_report(|r| r.children[0].path.clone());
        }
        settle(&app);
        let pixels = draw(&mut app, &mut gpu, &mut text, page == PAGE_COUNT);
        save_png(&out.join(format!("{name}-{page:02}.png")), W, h, &pixels).unwrap();
    }
}

#[test]
#[ignore = "needs a GPU, writes images"]
fn screenshots_dark() {
    screenshots("dark", 1700, true, false);
}

#[test]
#[ignore = "needs a GPU, writes images"]
fn screenshots_light() {
    screenshots("light", 860, false, false);
}

#[test]
#[ignore = "needs a GPU, writes images"]
fn screenshots_narrow() {
    screenshots("narrow", 860, true, true);
}
