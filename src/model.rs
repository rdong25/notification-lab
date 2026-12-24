use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClickAction {
    None,
    OpenUrl,
    ActivateApp,
    RunCommand,
}

impl ClickAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::OpenUrl => "URL",
            Self::ActivateApp => "App",
            Self::RunCommand => "Shell",
        }
    }

    pub fn raw(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::OpenUrl => "openURL",
            Self::ActivateApp => "activateApp",
            Self::RunCommand => "runCommand",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "openURL" | "openUrl" => Self::OpenUrl,
            "activateApp" => Self::ActivateApp,
            "runCommand" => Self::RunCommand,
            _ => Self::None,
        }
    }

    pub const ALL: [Self; 4] = [Self::None, Self::OpenUrl, Self::ActivateApp, Self::RunCommand];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Passive,
    Active,
    TimeSensitive,
    Critical,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Self::Passive => "Passive",
            Self::Active => "Active",
            Self::TimeSensitive => "Time-sens.",
            Self::Critical => "Critical",
        }
    }

    pub fn raw(self) -> &'static str {
        match self {
            Self::Passive => "passive",
            Self::Active => "active",
            Self::TimeSensitive => "timeSensitive",
            Self::Critical => "critical",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().replace('-', "").as_str() {
            "passive" => Some(Self::Passive),
            "active" => Some(Self::Active),
            "timesensitive" => Some(Self::TimeSensitive),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }

    pub const ALL: [Self; 4] = [Self::Passive, Self::Active, Self::TimeSensitive, Self::Critical];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionButton {
    #[serde(default = "new_id")]
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub destructive: bool,
    /// SF Symbol name. macOS draws it on the action; other hosts keep the name for the snippet.
    #[serde(default)]
    pub symbol: String,
}

impl ActionButton {
    pub const MAX: usize = 4;
    pub const SYMBOLS: &'static [&'static str] = &[
        "checkmark",
        "xmark",
        "clock",
        "bell.slash",
        "arrowshape.turn.up.left",
        "star",
        "trash",
        "archivebox",
        "eye",
        "video",
        "phone",
        "calendar",
        "flag",
        "hand.thumbsup",
    ];

    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            title: title.into(),
            destructive: false,
            symbol: String::new(),
        }
    }
}

fn new_id() -> Uuid {
    Uuid::new_v4()
}

pub struct SoundChoice;

impl SoundChoice {
    pub const NONE: &'static str = "none";
    pub const DEFAULT: &'static str = "default";

    /// System sound names. On macOS these match `/System/Library/Sounds`.
    /// Elsewhere the lab keeps the same names so templates and snippets stay portable.
    pub fn system() -> Vec<String> {
        #[cfg(target_os = "macos")]
        {
            let mut names: Vec<String> = std::fs::read_dir("/System/Library/Sounds")
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(str::to_string)
                })
                .collect();
            names.sort();
            names
        }
        #[cfg(not(target_os = "macos"))]
        {
            [
                "Basso", "Blow", "Bottle", "Frog", "Funk", "Glass", "Hero", "Morse", "Ping",
                "Pop", "Purr", "Sosumi", "Submarine", "Tink",
            ]
            .into_iter()
            .map(str::to_string)
            .collect()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    #[serde(default = "new_id")]
    pub id: Uuid,
    #[serde(default = "untitled")]
    pub name: String,
    #[serde(default = "bell")]
    pub symbol: String,
    #[serde(default = "default_title")]
    pub title: String,
    #[serde(default = "default_subtitle")]
    pub subtitle: String,
    #[serde(default = "default_message")]
    pub message: String,
    #[serde(default = "default_sound")]
    pub sound: String,
    #[serde(default = "default_level")]
    pub level: Level,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub delay: f64,
    #[serde(default = "one")]
    pub repeat_count: i32,
    #[serde(default)]
    pub badge_enabled: bool,
    #[serde(default = "one")]
    pub badge: i32,
    #[serde(default = "click_none")]
    pub click_action: ClickAction,
    #[serde(default = "default_url")]
    pub url: String,
    #[serde(default = "default_bundle")]
    pub bundle_id: String,
    #[serde(default = "default_command")]
    pub command: String,
    #[serde(default)]
    pub actions_enabled: bool,
    #[serde(default = "default_actions")]
    pub actions: Vec<ActionButton>,
    #[serde(default)]
    pub reply_enabled: bool,
    #[serde(default = "default_reply_button")]
    pub reply_button_title: String,
    #[serde(default = "default_reply_placeholder")]
    pub reply_placeholder: String,
    #[serde(default = "yes")]
    pub report_dismiss: bool,
    #[serde(default)]
    pub image_path: Option<String>,
}

fn untitled() -> String { "Untitled".into() }
fn bell() -> String { "bell".into() }
fn default_title() -> String { "Build finished".into() }
fn default_subtitle() -> String { "notification-lab · main".into() }
fn default_message() -> String { "All 128 tests passed in 14.2s.".into() }
fn default_sound() -> String { SoundChoice::DEFAULT.into() }
fn default_level() -> Level { Level::Active }
fn one() -> i32 { 1 }
fn click_none() -> ClickAction { ClickAction::None }
fn default_url() -> String { "https://example.com".into() }
fn default_bundle() -> String { "com.apple.Terminal".into() }
fn default_command() -> String { "echo notification clicked".into() }
fn default_actions() -> Vec<ActionButton> {
    vec![ActionButton::new("View"), ActionButton::new("Snooze")]
}
fn default_reply_button() -> String { "Reply".into() }
fn default_reply_placeholder() -> String { "Type a reply…".into() }
fn yes() -> bool { true }

impl Default for Template {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: untitled(),
            symbol: bell(),
            title: default_title(),
            subtitle: default_subtitle(),
            message: default_message(),
            sound: default_sound(),
            level: Level::Active,
            group_id: String::new(),
            thread_id: String::new(),
            delay: 0.0,
            repeat_count: 1,
            badge_enabled: false,
            badge: 1,
            click_action: ClickAction::None,
            url: default_url(),
            bundle_id: default_bundle(),
            command: default_command(),
            actions_enabled: false,
            actions: default_actions(),
            reply_enabled: false,
            reply_button_title: default_reply_button(),
            reply_placeholder: default_reply_placeholder(),
            report_dismiss: true,
            image_path: None,
        }
    }
}

impl Template {
    pub const SYMBOLS: &'static [&'static str] = &[
        "bell", "bell.badge", "link", "rectangle.split.2x1", "text.bubble",
        "arrow.triangle.2.circlepath", "timer", "square.stack.3d.up", "speaker.slash",
        "hammer", "exclamationmark.triangle", "envelope", "calendar", "checkmark.seal",
        "terminal", "photo",
    ];

    pub fn traits(&self) -> Vec<String> {
        let mut traits = Vec::new();
        if self.delay > 0.0 {
            traits.push(format!("{}s", self.delay as i32));
        }
        if self.repeat_count > 1 {
            traits.push(format!("×{}", self.repeat_count));
        }
        if !self.group_id.is_empty() {
            traits.push("grp".into());
        }
        if self.actions_enabled || self.reply_enabled {
            traits.push("btn".into());
        }
        if self.click_action != ClickAction::None {
            traits.push(self.click_action.label().to_ascii_lowercase());
        }
        traits
    }

    pub fn defaults() -> Vec<Self> {
        let mut basic = Self { name: "Basic".into(), symbol: "bell".into(), ..Self::default() };

        let mut url = Self { name: "Open URL on click".into(), symbol: "link".into(), ..Self::default() };
        url.title = "Pull request approved".into();
        url.subtitle = "#482 · Add notification tester".into();
        url.message = "Click to open it in your browser.".into();
        url.click_action = ClickAction::OpenUrl;

        let mut actions = Self { name: "Action buttons".into(), symbol: "rectangle.split.2x1".into(), ..Self::default() };
        actions.title = "Meeting in 5 minutes".into();
        actions.subtitle = "Design review".into();
        actions.message = "Zoom link is in the invite.".into();
        actions.actions_enabled = true;
        actions.actions = vec![
            ActionButton { symbol: "video".into(), ..ActionButton::new("Join") },
            ActionButton { symbol: "clock".into(), ..ActionButton::new("Snooze") },
            ActionButton { destructive: true, symbol: "xmark".into(), ..ActionButton::new("Decline") },
        ];

        let mut reply = Self { name: "Inline reply".into(), symbol: "text.bubble".into(), ..Self::default() };
        reply.title = "Alex".into();
        reply.subtitle.clear();
        reply.message = "Are we still on for lunch?".into();
        reply.reply_enabled = true;
        reply.sound = "Glass".into();

        let mut replace = Self { name: "Replace by group".into(), symbol: "arrow.triangle.2.circlepath".into(), ..Self::default() };
        replace.title = "Uploading…".into();
        replace.subtitle = "video-final.mov".into();
        replace.message = "Send repeatedly — each one replaces the last.".into();
        replace.group_id = "upload-progress".into();
        replace.sound = SoundChoice::NONE.into();

        let mut delayed = Self { name: "Delayed 5 s".into(), symbol: "timer".into(), ..Self::default() };
        delayed.title = "Reminder".into();
        delayed.subtitle.clear();
        delayed.message = "Switch apps — this arrives in 5 seconds.".into();
        delayed.delay = 5.0;

        let mut burst = Self { name: "Burst of 5".into(), symbol: "square.stack.3d.up".into(), ..Self::default() };
        burst.title = "New message".into();
        burst.subtitle.clear();
        burst.message = "Testing how notifications stack.".into();
        burst.repeat_count = 5;
        burst.thread_id = "burst".into();

        let mut silent = Self { name: "Passive, silent".into(), symbol: "speaker.slash".into(), ..Self::default() };
        silent.title = "Background sync complete".into();
        silent.subtitle.clear();
        silent.message = "Delivered quietly to Notification Center.".into();
        silent.level = Level::Passive;
        silent.sound = SoundChoice::NONE.into();

        basic.name = "Basic".into();
        vec![basic, url, actions, reply, replace, delayed, burst, silent]
    }

    pub fn category_signature(&self) -> String {
        let mut parts = Vec::new();
        if self.actions_enabled {
            for action in self.actions.iter().take(ActionButton::MAX) {
                parts.push(format!(
                    "{}{}@{}",
                    action.title,
                    if action.destructive { "!" } else { "" },
                    action.symbol
                ));
            }
        }
        if self.reply_enabled {
            parts.push(format!("reply:{}:{}", self.reply_button_title, self.reply_placeholder));
        }
        parts.push(if self.report_dismiss { "dismiss" } else { "nodismiss" }.into());
        parts.join("|")
    }

    pub fn sound_file(&self) -> String {
        match self.sound.as_str() {
            SoundChoice::NONE => "—".into(),
            SoundChoice::DEFAULT => "default".into(),
            other => format!("{other}.aiff"),
        }
    }

    pub fn user_info_json(&self) -> String {
        let mut info = serde_json::Map::new();
        info.insert("click".into(), self.click_action.raw().into());
        info.insert("template".into(), self.id.to_string().into());
        match self.click_action {
            ClickAction::None => {}
            ClickAction::OpenUrl => {
                info.insert("url".into(), self.url.clone().into());
            }
            ClickAction::ActivateApp => {
                info.insert("bundleID".into(), self.bundle_id.clone().into());
            }
            ClickAction::RunCommand => {
                info.insert("command".into(), self.command.clone().into());
            }
        }
        let actions = if self.actions_enabled {
            self.actions.iter().map(|a| serde_json::Value::String(a.title.clone())).collect()
        } else {
            Vec::new()
        };
        info.insert("actions".into(), serde_json::Value::Array(actions));
        serde_json::to_string_pretty(&serde_json::Value::Object(info)).unwrap_or_else(|_| "{}".into())
    }

    /// Swift `UserNotifications` code for this template. macOS remains the rich posting target.
    pub fn swift_snippet(&self) -> String {
        fn lit(value: &str) -> String {
            format!(
                "\"{}\"",
                value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
            )
        }

        let mut out = vec!["import UserNotifications".into(), String::new()];
        let center = "UNUserNotificationCenter.current()";
        let has_category = self.actions_enabled || self.reply_enabled || self.report_dismiss;

        if has_category {
            let mut acts = Vec::new();
            if self.actions_enabled {
                for (i, action) in self.actions.iter().take(ActionButton::MAX).enumerate() {
                    if action.title.is_empty() {
                        continue;
                    }
                    let icon = if action.symbol.is_empty() {
                        String::new()
                    } else {
                        format!(
                            ",\n                          icon: UNNotificationActionIcon(systemImageName: {})",
                            lit(&action.symbol)
                        )
                    };
                    acts.push(format!(
                        "    UNNotificationAction(identifier: \"action.{i}\", title: {}, options: {}{icon}),",
                        lit(&action.title),
                        if action.destructive { "[.destructive]" } else { "[]" }
                    ));
                }
            }
            if self.reply_enabled {
                acts.push(format!(
                    "    UNTextInputNotificationAction(identifier: \"reply\", title: {}, options: [],",
                    lit(&self.reply_button_title)
                ));
                acts.push(format!(
                    "                                  textInputButtonTitle: \"Send\", textInputPlaceholder: {}),",
                    lit(&self.reply_placeholder)
                ));
            }
            out.push("let category = UNNotificationCategory(".into());
            out.push("  identifier: \"lab.category\",".into());
            if acts.is_empty() {
                out.push("  actions: [],".into());
            } else {
                out.push("  actions: [".into());
                out.extend(acts.into_iter().map(|line| format!("  {line}")));
                out.push("  ],".into());
            }
            out.push("  intentIdentifiers: [],".into());
            out.push(format!(
                "  options: {})",
                if self.report_dismiss { "[.customDismissAction]" } else { "[]" }
            ));
            out.push(format!("{center}.setNotificationCategories([category])"));
            out.push(String::new());
        }

        out.push("let content = UNMutableNotificationContent()".into());
        if !self.title.is_empty() {
            out.push(format!("content.title = {}", lit(&self.title)));
        }
        if !self.subtitle.is_empty() {
            out.push(format!("content.subtitle = {}", lit(&self.subtitle)));
        }
        out.push(format!("content.body = {}", lit(&self.message)));
        match self.sound.as_str() {
            SoundChoice::NONE => {}
            SoundChoice::DEFAULT => out.push("content.sound = .default".into()),
            other => out.push(format!(
                "content.sound = UNNotificationSound(named: .init(\"{other}.aiff\"))"
            )),
        }
        if self.level != Level::Active {
            out.push(format!("content.interruptionLevel = .{}", self.level.raw()));
        }
        if !self.thread_id.is_empty() {
            out.push(format!("content.threadIdentifier = {}", lit(&self.thread_id)));
        }
        if self.badge_enabled {
            out.push(format!("content.badge = {}", self.badge));
        }
        if has_category {
            out.push("content.categoryIdentifier = \"lab.category\"".into());
        }
        match self.click_action {
            ClickAction::None => {}
            ClickAction::OpenUrl => out.push(format!("content.userInfo = [\"url\": {}]", lit(&self.url))),
            ClickAction::ActivateApp => {
                out.push(format!("content.userInfo = [\"bundleID\": {}]", lit(&self.bundle_id)))
            }
            ClickAction::RunCommand => {
                out.push(format!("content.userInfo = [\"command\": {}]", lit(&self.command)))
            }
        }
        if let Some(path) = &self.image_path {
            out.push("content.attachments = [try UNNotificationAttachment(".into());
            out.push(format!(
                "  identifier: \"image\", url: URL(fileURLWithPath: {}))]",
                lit(path)
            ));
        }
        out.push(String::new());

        let trigger = if self.delay > 0.0 {
            format!(
                "UNTimeIntervalNotificationTrigger(timeInterval: {}, repeats: false)",
                self.delay as i32
            )
        } else {
            "nil".into()
        };
        let ident = if self.group_id.is_empty() {
            "UUID().uuidString".into()
        } else {
            lit(&self.group_id)
        };
        if self.repeat_count > 1 {
            out.push(format!("for _ in 0..<{} {{", self.repeat_count));
            out.push(format!(
                "  let request = UNNotificationRequest(identifier: {ident}, content: content, trigger: {trigger})"
            ));
            out.push(format!("  try await {center}.add(request)"));
            out.push("}".into());
        } else {
            out.push(format!(
                "let request = UNNotificationRequest(identifier: {ident}, content: content, trigger: {trigger})"
            ));
            out.push(format!("try await {center}.add(request)"));
        }
        out.join("\n")
    }

    pub fn title_issue(&self) -> Option<&'static str> {
        let title = self.title.trim();
        if let Some(last) = title.chars().last() {
            if ".!?:;,".contains(last) {
                return Some("Apple HIG: titles use title case and no ending punctuation.");
            }
        }
        if title.to_ascii_lowercase().contains("notification lab") {
            return Some("Apple HIG: don't include the app name. The system already shows the app icon.");
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    Sent,
    Scheduled,
    Delivered,
    Presented,
    Clicked,
    Action,
    Reply,
    Dismissed,
    Removed,
    Command,
    Info,
    Warning,
    Error,
}

impl EventKind {
    pub fn raw(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Scheduled => "scheduled",
            Self::Delivered => "delivered",
            Self::Presented => "presented",
            Self::Clicked => "clicked",
            Self::Action => "action",
            Self::Reply => "reply",
            Self::Dismissed => "dismissed",
            Self::Removed => "removed",
            Self::Command => "command",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    pub fn is_interaction(self) -> bool {
        matches!(self, Self::Clicked | Self::Action | Self::Reply | Self::Dismissed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEvent {
    pub id: Uuid,
    pub at: chrono::DateTime<chrono::Local>,
    pub kind: EventKind,
    pub title: String,
    pub detail: String,
    pub template_id: Option<Uuid>,
    pub template_name: String,
    pub notification_id: String,
}

impl LogEvent {
    pub fn new(kind: EventKind, title: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            at: chrono::Local::now(),
            kind,
            title: title.into(),
            detail: String::new(),
            template_id: None,
            template_name: String::new(),
            notification_id: String::new(),
        }
    }

    pub fn time_label(&self) -> String {
        self.at.format("%H:%M:%S%.3f").to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveredItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub thread: String,
    pub category: String,
    pub at: chrono::DateTime<chrono::Local>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingItem {
    pub id: String,
    pub title: String,
    pub fire_at: chrono::DateTime<chrono::Local>,
    pub interval: f64,
    pub template_id: Option<Uuid>,
    pub template_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prefs {
    #[serde(default)]
    pub cli_banner_dismissed: bool,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub acknowledged: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            cli_banner_dismissed: false,
            appearance: Appearance::Dark,
            acknowledged: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    #[default]
    Dark,
}

pub fn load_templates() -> Option<Vec<Template>> {
    let data = std::fs::read(crate::paths::templates_path()).ok()?;
    let list: Vec<Template> = serde_json::from_slice(&data).ok()?;
    if list.is_empty() { None } else { Some(list) }
}

pub fn save_templates(templates: &[Template]) -> std::io::Result<()> {
    crate::paths::ensure_data_dir()?;
    let data = serde_json::to_vec_pretty(templates)?;
    let path = crate::paths::templates_path();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub fn load_prefs() -> Prefs {
    std::fs::read(crate::paths::prefs_path())
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &Prefs) {
    if crate::paths::ensure_data_dir().is_err() {
        return;
    }
    if let Ok(data) = serde_json::to_vec_pretty(prefs) {
        let _ = std::fs::write(crate::paths::prefs_path(), data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_includes_title_and_request() {
        let template = Template::default();
        let snippet = template.swift_snippet();
        assert!(snippet.contains("content.title = \"Build finished\""));
        assert!(snippet.contains("UNNotificationRequest"));
    }

    #[test]
    fn defaults_cover_the_library() {
        assert_eq!(Template::defaults().len(), 8);
    }
}
