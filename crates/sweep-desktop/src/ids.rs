//! Action and text-field IDs shared by the views and the action handler.

use crate::*;

pub const ACT_SCAN: ActionId = 1;
pub const ACT_CANCEL_SCAN: ActionId = 2;
pub const ACT_PICK_FOLDER: ActionId = 3;
pub const ACT_TRASH_OPEN: ActionId = 4;
pub const ACT_TRASH_CANCEL: ActionId = 5;
pub const ACT_TRASH_CONFIRM: ActionId = 6;
pub const ACT_SELECT_ALL: ActionId = 7;
pub const ACT_SELECT_NONE: ActionId = 8;
pub const ACT_SIDEBAR_TOGGLE: ActionId = 10;
pub const ACT_OPEN_FDA: ActionId = 11;
pub const ACT_EMPTY_TRASH_OPEN: ActionId = 12;
pub const ACT_EMPTY_TRASH_CANCEL: ActionId = 13;
pub const ACT_EMPTY_TRASH_CONFIRM: ActionId = 14;
pub const ACT_PAGE_BASE: ActionId = 700;
pub const ACT_REPOS_SCAN: ActionId = 720;
pub const ACT_REPO_SELECT_DORMANT: ActionId = 721;
pub const ACT_REPO_TRASH_OPEN: ActionId = 722;
pub const ACT_REPO_TRASH_CANCEL: ActionId = 723;
pub const ACT_REPO_TRASH_CONFIRM: ActionId = 724;
pub const ACT_APPS_SCAN: ActionId = 725;
pub const ACT_APP_REMOVE_CANCEL: ActionId = 726;
pub const ACT_APP_REMOVE_CONFIRM: ActionId = 727;
pub const ACT_PLAN_LOCAL: ActionId = 728;
pub const ACT_PLAN_AI: ActionId = 729;
pub const ACT_PLAN_CLEAR: ActionId = 730;
pub const ACT_PLAN_APPLY: ActionId = 731;
pub const ACT_RULES_PREVIEW: ActionId = 732;
pub const ACT_REPO_FILTER_BASE: ActionId = 740;
/// Room for each `*_BASE + index` block below. Every indexed block owns its range
/// exclusively; `action_ids_never_overlap` checks it.
pub const SLOTS: ActionId = 100;
pub const ACT_RULE_TOGGLE_BASE: ActionId = 2_000;
pub const ACT_PALETTE_OPEN: ActionId = 800;
pub const ACT_PALETTE_CLOSE: ActionId = 801;
pub const ACT_THEME_TOGGLE: ActionId = 802;
/// `Cmd/Ctrl+K`: opens the palette, or closes it when open.
pub const ACT_PALETTE_TOGGLE: ActionId = 803;
pub const ACT_CHART_MODE_BASE: ActionId = 810;
pub const ACT_AI_HEALTH_CHECK: ActionId = 820;
pub const ACT_AI_PRESET_BASE: ActionId = 825;
pub const ACT_SYS_REFRESH: ActionId = 830;
pub const ACT_SYS_DEV_ONLY: ActionId = 831;
pub const ACT_SYS_KILL_CANCEL: ActionId = 832;
pub const ACT_SYS_KILL_CONFIRM: ActionId = 833;
pub const ACT_DEEP_SCAN: ActionId = 840;
pub const ACT_DEEP_CAT_BASE: ActionId = 841;
pub const ACT_DEEP_TRASH_OPEN: ActionId = 846;
pub const ACT_DEEP_TRASH_CANCEL: ActionId = 847;
pub const ACT_DEEP_TRASH_CONFIRM: ActionId = 848;
pub const ACT_DEEP_DOCKER_PRUNE_OPEN: ActionId = 849;
pub const ACT_DEEP_DOCKER_PRUNE_CANCEL: ActionId = 850;
pub const ACT_DEEP_DOCKER_PRUNE_CONFIRM: ActionId = 851;
pub const ACT_CLUTTER_SCAN: ActionId = 860;
pub const ACT_CLUTTER_KIND_BASE: ActionId = 861;
pub const ACT_CLUTTER_SELECT_ALL: ActionId = 866;
pub const ACT_CLUTTER_CLEAR: ActionId = 867;
pub const ACT_CLUTTER_TRASH_OPEN: ActionId = 868;
pub const ACT_CLUTTER_TRASH_CANCEL: ActionId = 869;
pub const ACT_CLUTTER_TRASH_CONFIRM: ActionId = 870;
pub const ACT_RULE_AGE_BASE: ActionId = 880;
pub const ACT_RULE_ACTION_BASE: ActionId = 885;
pub const ACT_RULE_ADD: ActionId = 890;
pub const ACT_RULE_AUTO_TOGGLE: ActionId = 892;
pub const ACT_RULE_DELETE_BASE: ActionId = 2_100;
pub const ACT_INDEX_REFRESH: ActionId = 910;
pub const ACT_INDEX_CANCEL: ActionId = 911;
pub const ACT_EXPLORER_UP: ActionId = 912;
pub const ACT_EXPLORER_SORT_BASE: ActionId = 915;
pub const ACT_EXPLORER_OPEN_DIR: ActionId = 920;
pub const ACT_EXPLORER_REVEAL: ActionId = 921;
pub const ACT_EXPLORER_COPY_PATH: ActionId = 922;
pub const ACT_EXPLORER_SCAN_HERE: ActionId = 923;
pub const ACT_EXPLORER_TRASH_OPEN: ActionId = 924;
pub const ACT_EXPLORER_TRASH_CANCEL: ActionId = 925;
pub const ACT_EXPLORER_TRASH_CONFIRM: ActionId = 926;
pub const ACT_EXPLORER_OPEN_FILE: ActionId = 927;
pub const ACT_EXPLORER_CLEAR_QUERY: ActionId = 928;
pub const ACT_FILES_CLEAR_QUERY: ActionId = 929;
pub const ACT_CANCEL_ALL_JOBS: ActionId = 930;
pub const ACT_MAP_OPEN_EXPLORER: ActionId = 931;
pub const ACT_UPDATE_CHECK: ActionId = 940;
pub const ACT_UPDATE_DOWNLOAD: ActionId = 941;
pub const ACT_UPDATE_INSTALL: ActionId = 942;
pub const ACT_UPDATE_OPEN_URL: ActionId = 943;
pub const ACT_UPDATE_DISMISS: ActionId = 944;
pub const ACT_PREF_NOTIFY_SCAN: ActionId = 950;
pub const ACT_PREF_NOTIFY_CLEAN: ActionId = 951;
pub const ACT_PREF_AUTO_UPDATE: ActionId = 952;
pub const ACT_PREF_TOAST_BASE: ActionId = 955;
pub const ACT_BACKUP_MODE_COPY: ActionId = 960;
pub const ACT_BACKUP_MODE_OFFLOAD: ActionId = 961;
pub const ACT_BACKUP_COMPRESS_TOGGLE: ActionId = 962;
pub const ACT_BACKUP_RUN_ROOT: ActionId = 963;
pub const ACT_BACKUP_ADD_TARGET: ActionId = 964;
pub const ACT_BACKUP_KIND_BASE: ActionId = 965;
pub const ACT_EXPLORER_BACKUP: ActionId = 970;
pub const ACT_EXPLORER_OFFLOAD: ActionId = 971;
pub const ACT_BACKUP_PICK_LOCAL: ActionId = 972;
pub const ACT_EXCLUDE_ADD: ActionId = 973;
pub const ACT_EXPLORER_EXCLUDE: ActionId = 974;
pub const ACT_FILES_EXPORT: ActionId = 975;
pub const ACT_DUP_EXPORT: ActionId = 976;
pub const ACT_FILES_SELECT_ALL: ActionId = 977;
/// Plus the index in `ExplorerSort::ALL`.
pub const ACT_FILES_SORT_BASE: ActionId = 980;
/// Plus the index in [`ThemeChoice::ALL`].
pub const ACT_THEME_BASE: ActionId = 983;
pub const ACT_EXPLORER_COPY_FILE: ActionId = 986;
pub const ACT_COPY_DONE: ActionId = 987;
pub const ACT_COPY_FAILED: ActionId = 988;
/// A drag out of the window ended; nothing changes in the app.
pub const ACT_DRAGGED_OUT: ActionId = 989;
/// Plus the index in [`Background::ALL`].
pub const ACT_BACKGROUND_BASE: ActionId = 990;
pub const ACT_GLASS_TOGGLE: ActionId = 998;
/// Plus the index in [`GlassBlur::ALL`].
pub const ACT_GLASS_BLUR_BASE: ActionId = 2_900;
pub const ACT_GLASS_TRANSPARENCY: ActionId = 2_903;
pub const ACT_GLASS_SHINE: ActionId = 2_904;
pub const ACT_FDA_HIDE: ActionId = 2_905;
pub const ACT_BACKUP_SELECT_BASE: ActionId = 2_200;
pub const ACT_BACKUP_TEST_BASE: ActionId = 2_300;
pub const ACT_BACKUP_DELETE_BASE: ActionId = 2_400;
pub const ACT_BACKUP_RESTORE_BASE: ActionId = 2_500;
/// Plus the index in the open folder's list of changes.
pub const ACT_GROWTH_BASE: ActionId = 2_600;
/// Plus the index in the exclusion list.
pub const ACT_EXCLUDE_REMOVE_BASE: ActionId = 2_700;
/// Plus the toast's id modulo [`SLOTS`].
pub const ACT_TOAST_BASE: ActionId = 2_800;

pub const FIELD_PALETTE: u64 = 1;
pub const FIELD_REPO_SEARCH: u64 = 2;
pub const FIELD_APP_SEARCH: u64 = 3;
pub const FIELD_AI_PROMPT: u64 = 4;
pub const FIELD_SYS_SEARCH: u64 = 5;
pub const FIELD_RULE_NAME: u64 = 6;
pub const FIELD_RULE_EXTS: u64 = 7;
pub const FIELD_FILES_SEARCH: u64 = 8;
pub const FIELD_EXPLORER_SEARCH: u64 = 9;
pub const FIELD_BACKUP_NAME: u64 = 10;
pub const FIELD_BACKUP_LOCAL_PATH: u64 = 11;
pub const FIELD_BACKUP_S3_ENDPOINT: u64 = 12;
pub const FIELD_BACKUP_S3_REGION: u64 = 13;
pub const FIELD_BACKUP_S3_BUCKET: u64 = 14;
pub const FIELD_BACKUP_S3_PREFIX: u64 = 15;
pub const FIELD_BACKUP_S3_ACCESS_KEY: u64 = 16;
pub const FIELD_BACKUP_S3_SECRET_KEY: u64 = 17;
pub const FIELD_BACKUP_DAV_URL: u64 = 18;
pub const FIELD_BACKUP_DAV_USER: u64 = 19;
pub const FIELD_BACKUP_DAV_PASS: u64 = 20;
pub const FIELD_BACKUP_RCLONE_REMOTE: u64 = 21;
pub const FIELD_BACKUP_RCLONE_PATH: u64 = 22;

pub const AI_PRESETS: [(&str, &str); 3] = [
    (
        "Group by type",
        "Organize loose top-level files cleanly into category subfolders (Documents, Images, Archives, Code, Installers).",
    ),
    (
        "Clean stale installers",
        "Flag installer files (.dmg, .pkg, .exe, .msi, .deb) older than 30 days for Trash and keep recent ones.",
    ),
    (
        "Archive old docs",
        "Group old PDF, Office, and CSV documents into Documents/ without deleting anything.",
    ),
];

pub const RULE_AGE_CHOICES: [u64; 4] = [7, 30, 60, 90];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `BASE + index` block with the width its `on_action` arm matches.
    /// Add new indexed blocks here: an overlap silently routes clicks to the wrong handler.
    const BLOCKS: &[(&str, ActionId, ActionId)] = &[
        ("size", ACT_SIZE_BASE, 4),
        ("age", ACT_AGE_BASE, 4),
        ("type", ACT_TYPE_BASE, ACT_FILES_REFRESH - ACT_TYPE_BASE),
        ("root", ACT_ROOT_BASE, SLOTS),
        ("drill", ACT_DRILL_BASE, SLOTS),
        ("crumb", ACT_CRUMB_BASE, SLOTS),
        ("group toggle", ACT_GROUP_TOGGLE_BASE, SLOTS),
        ("group expand", ACT_GROUP_EXPAND_BASE, SLOTS),
        ("drive", ACT_DRIVE_BASE, SLOTS),
        ("page", ACT_PAGE_BASE, crate::PAGE_COUNT as ActionId),
        ("repo filter", ACT_REPO_FILTER_BASE, 4),
        ("chart mode", ACT_CHART_MODE_BASE, 4),
        (
            "ai preset",
            ACT_AI_PRESET_BASE,
            AI_PRESETS.len() as ActionId,
        ),
        ("deep cat", ACT_DEEP_CAT_BASE, 5),
        ("clutter kind", ACT_CLUTTER_KIND_BASE, 5),
        ("rule age", ACT_RULE_AGE_BASE, 4),
        ("rule action", ACT_RULE_ACTION_BASE, 2),
        ("explorer sort", ACT_EXPLORER_SORT_BASE, 3),
        ("pref toast", ACT_PREF_TOAST_BASE, 4),
        ("backup kind", ACT_BACKUP_KIND_BASE, 4),
        ("undo", ACT_UNDO_BASE, 10 * SLOTS),
        ("rule toggle", ACT_RULE_TOGGLE_BASE, SLOTS),
        ("rule delete", ACT_RULE_DELETE_BASE, SLOTS),
        ("backup select", ACT_BACKUP_SELECT_BASE, SLOTS),
        ("backup test", ACT_BACKUP_TEST_BASE, SLOTS),
        ("backup delete", ACT_BACKUP_DELETE_BASE, SLOTS),
        ("backup restore", ACT_BACKUP_RESTORE_BASE, SLOTS),
        ("files sort", ACT_FILES_SORT_BASE, 3),
        ("theme", ACT_THEME_BASE, 3),
        ("glass blur", ACT_GLASS_BLUR_BASE, 3),
        ("growth", ACT_GROWTH_BASE, SLOTS),
        ("exclude remove", ACT_EXCLUDE_REMOVE_BASE, SLOTS),
        ("toast", ACT_TOAST_BASE, SLOTS),
    ];

    /// Single-purpose IDs that must not fall inside any block.
    const SINGLES: &[(&str, ActionId)] = &[
        ("files refresh", ACT_FILES_REFRESH),
        ("repos scan", ACT_REPOS_SCAN),
        ("plan apply", ACT_PLAN_APPLY),
        ("rules preview", ACT_RULES_PREVIEW),
        ("palette open", ACT_PALETTE_OPEN),
        ("palette toggle", ACT_PALETTE_TOGGLE),
        ("exclude add", ACT_EXCLUDE_ADD),
        ("explorer exclude", ACT_EXPLORER_EXCLUDE),
        ("files export", ACT_FILES_EXPORT),
        ("duplicates export", ACT_DUP_EXPORT),
        ("files select all", ACT_FILES_SELECT_ALL),
        ("ai health", ACT_AI_HEALTH_CHECK),
        ("sys refresh", ACT_SYS_REFRESH),
        ("deep scan", ACT_DEEP_SCAN),
        ("clutter scan", ACT_CLUTTER_SCAN),
        ("rule add", ACT_RULE_ADD),
        ("rule auto", ACT_RULE_AUTO_TOGGLE),
        ("index refresh", ACT_INDEX_REFRESH),
        ("explorer up", ACT_EXPLORER_UP),
        ("explorer open dir", ACT_EXPLORER_OPEN_DIR),
        ("cancel all", ACT_CANCEL_ALL_JOBS),
        ("map explorer", ACT_MAP_OPEN_EXPLORER),
        ("update check", ACT_UPDATE_CHECK),
        ("update dismiss", ACT_UPDATE_DISMISS),
        ("pref notify scan", ACT_PREF_NOTIFY_SCAN),
        ("pref auto update", ACT_PREF_AUTO_UPDATE),
        ("backup mode copy", ACT_BACKUP_MODE_COPY),
        ("backup run", ACT_BACKUP_RUN_ROOT),
        ("backup add", ACT_BACKUP_ADD_TARGET),
        ("explorer backup", ACT_EXPLORER_BACKUP),
        ("explorer offload", ACT_EXPLORER_OFFLOAD),
        ("backup pick local", ACT_BACKUP_PICK_LOCAL),
        ("explorer copy file", ACT_EXPLORER_COPY_FILE),
        ("copy done", ACT_COPY_DONE),
        ("copy failed", ACT_COPY_FAILED),
        ("dragged out", ACT_DRAGGED_OUT),
        ("glass transparency", ACT_GLASS_TRANSPARENCY),
        ("glass shine", ACT_GLASS_SHINE),
        ("hide access banner", ACT_FDA_HIDE),
    ];

    #[test]
    fn action_ids_never_overlap() {
        for (i, &(a, a0, aw)) in BLOCKS.iter().enumerate() {
            for &(b, b0, bw) in &BLOCKS[i + 1..] {
                assert!(
                    a0 + aw <= b0 || b0 + bw <= a0,
                    "{a} {a0}..{} overlaps {b} {b0}..{}",
                    a0 + aw,
                    b0 + bw
                );
            }
            for &(s, id) in SINGLES {
                assert!(
                    !(a0..a0 + aw).contains(&id),
                    "{s} ({id}) is inside {a} {a0}..{}",
                    a0 + aw
                );
            }
            // Open-ended `a >= BASE` arms start at ACT_JUNK_BASE; blocks must stay below it.
            assert!(a0 + aw <= ACT_JUNK_BASE, "{a} reaches the open-ended range");
        }
    }
}
