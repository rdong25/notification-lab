use crate::model::{Level, Template};
use crate::service::{LabService, Permission};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckStatus {
    Problem,
    Warning,
    Unknown,
    Info,
    Ok,
}

impl CheckStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Problem => "problem",
            Self::Warning => "warning",
            Self::Unknown => "can't check",
            Self::Info => "note",
            Self::Ok => "ok",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticCheck {
    pub id: String,
    pub title: String,
    pub status: CheckStatus,
    pub summary: String,
    pub why: String,
    pub steps: Vec<String>,
    pub actions: Vec<String>,
    pub evidence: Vec<String>,
    pub affects_banners: bool,
    pub acknowledgeable: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Diagnostics {
    pub checks: Vec<DiagnosticCheck>,
    pub acknowledged: Vec<String>,
}

impl Diagnostics {
    pub fn blockers(&self) -> Vec<&DiagnosticCheck> {
        self.checks
            .iter()
            .filter(|check| {
                check.affects_banners
                    && matches!(check.status, CheckStatus::Problem | CheckStatus::Warning)
                    && !self.acknowledged.iter().any(|id| id == &check.id)
            })
            .collect()
    }

    pub fn issue_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|check| {
                matches!(check.status, CheckStatus::Problem | CheckStatus::Warning)
                    && !self.acknowledged.iter().any(|id| id == &check.id)
            })
            .count()
    }

    pub fn run(&mut self, service: &LabService, template: Option<&Template>) {
        let mut checks = vec![
            permission_check(service),
            host_check(),
            capture_check(),
            focus_check(),
            displays_check(),
            level_check(template),
            sound_check(),
            quiet_delivery_check(template),
            platform_notes(),
        ];
        checks.sort_by_key(|check| check.status);
        self.checks = checks;
    }
}

fn permission_check(service: &LabService) -> DiagnosticCheck {
    let mut check = DiagnosticCheck {
        id: "permission".into(),
        title: "Permission".into(),
        status: CheckStatus::Ok,
        summary: "The lab can ask the host to show notifications".into(),
        why: String::new(),
        steps: Vec::new(),
        actions: Vec::new(),
        evidence: Vec::new(),
        affects_banners: true,
        acknowledgeable: false,
    };
    match service.permission {
        Permission::Unavailable => {
            check.status = CheckStatus::Problem;
            check.summary = "No notification service answered on this session".into();
            check.why = "Desktop notifications need a host service. On macOS that is UserNotifications, and the app must run from a bundle. On Linux it is the freedesktop notification daemon.".into();
            check.steps = vec![
                "Start a notification daemon, or run the lab inside a desktop session that provides one.".into(),
                "Send again. The lab still records the notification in its own center.".into(),
            ];
        }
        Permission::Unknown => {
            check.status = CheckStatus::Unknown;
            check.summary = "Permission has not been confirmed yet".into();
            check.steps = vec!["Send a test banner and see whether it appears.".into()];
            check.actions = vec!["Send Test Banner".into()];
        }
        Permission::Available => {}
    }
    check
}

fn host_check() -> DiagnosticCheck {
    if cfg!(target_os = "macos") {
        DiagnosticCheck {
            id: "style".into(),
            title: "Alert style".into(),
            status: CheckStatus::Info,
            summary: "macOS alert style decides whether a notification slides in".into(),
            why: "Style None files the notification in Notification Center and never shows a banner. Banners dismiss themselves. Alerts stay until dismissed.".into(),
            steps: vec![
                "Open System Settings → Notifications → Notification Lab.".into(),
                "Choose Banners or Alerts.".into(),
            ],
            actions: vec!["Open Notification Settings".into()],
            evidence: Vec::new(),
            affects_banners: true,
            acknowledgeable: false,
        }
    } else {
        DiagnosticCheck {
            id: "style".into(),
            title: "Host presentation".into(),
            status: CheckStatus::Info,
            summary: "This host presents notifications through its own daemon".into(),
            why: "macOS alert style, Notification Center listing, and the Dock badge are macOS behaviors. The lab still models them in the template and the preview.".into(),
            steps: vec!["Check the desktop notification settings for this session.".into()],
            actions: Vec::new(),
            evidence: vec![format!("os {}", std::env::consts::OS)],
            affects_banners: false,
            acknowledgeable: false,
        }
    }
}

fn capture_check() -> DiagnosticCheck {
    let mut check = DiagnosticCheck {
        id: "capture".into(),
        title: "Screen sharing / capture".into(),
        status: CheckStatus::Ok,
        summary: "No screen sharing, recording, or mirroring process detected".into(),
        why: "While the screen is shared or recorded, a host can hide banners so they do not leak into the stream. This check looks for known capture processes.".into(),
        steps: Vec::new(),
        actions: Vec::new(),
        evidence: Vec::new(),
        affects_banners: true,
        acknowledgeable: true,
    };
    let patterns = [
        ("CptHost", "Zoom screen share"),
        ("screensharingd", "Screen Sharing"),
        ("obs", "OBS Studio"),
        ("loom", "Loom"),
        ("ffmpeg", "ffmpeg capture"),
        ("wf-recorder", "wf-recorder"),
    ];
    if let Ok(output) = std::process::Command::new("ps").args(["-axo", "pid=,args="]).output() {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut hits = Vec::new();
        for line in text.lines() {
            let lower = line.to_ascii_lowercase();
            for (pattern, name) in patterns {
                if lower.contains(&pattern.to_ascii_lowercase()) && !lower.contains("notification-lab") {
                    check.evidence.push(line.trim().chars().take(96).collect());
                    if !hits.iter().any(|hit| hit == name) {
                        hits.push(name.to_string());
                    }
                }
            }
        }
        if !hits.is_empty() {
            check.status = CheckStatus::Warning;
            check.summary = format!("Running: {}. Banners may hide while the screen is captured.", hits.join(", "));
            check.steps = vec![
                "Stop the share or recording, then send again.".into(),
                "If banners still appear, mark this check Not an Issue.".into(),
            ];
        }
    }
    check
}

fn focus_check() -> DiagnosticCheck {
    if cfg!(target_os = "macos") {
        let path = dirs::home_dir()
            .unwrap_or_default()
            .join("Library/DoNotDisturb/DB/Assertions.json");
        let mut check = DiagnosticCheck {
            id: "focus".into(),
            title: "Focus / Do Not Disturb".into(),
            status: CheckStatus::Unknown,
            summary: "Focus state needs Full Disk Access to read automatically".into(),
            why: "An active Focus can file banners silently in Notification Center.".into(),
            steps: vec![
                "Check Control Center for an active Focus.".into(),
                "Turn it off, or allow Notification Lab.".into(),
            ],
            actions: Vec::new(),
            evidence: Vec::new(),
            affects_banners: true,
            acknowledgeable: false,
        };
        if let Ok(data) = std::fs::read(&path) {
            if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data) {
                let records = json["data"]
                    .as_array()
                    .and_then(|data| data.first())
                    .and_then(|first| first["storeAssertionRecords"].as_array())
                    .cloned()
                    .unwrap_or_default();
                if records.is_empty() {
                    check.status = CheckStatus::Ok;
                    check.summary = "No Focus is active".into();
                    check.steps.clear();
                } else {
                    check.status = CheckStatus::Problem;
                    check.summary = format!("Focus is on ({} assertion(s))", records.len());
                }
            }
        }
        check
    } else {
        DiagnosticCheck {
            id: "focus".into(),
            title: "Do Not Disturb".into(),
            status: CheckStatus::Unknown,
            summary: "This session does not expose a Focus database".into(),
            why: "Some desktops suppress notifications while Do Not Disturb is on. The lab cannot read that state here.".into(),
            steps: vec!["Check the desktop's Do Not Disturb control, then send a test banner.".into()],
            actions: Vec::new(),
            evidence: Vec::new(),
            affects_banners: true,
            acknowledgeable: true,
        }
    }
}

fn displays_check() -> DiagnosticCheck {
    let count = std::env::var("DISPLAY").ok().map(|_| 1).unwrap_or(0)
        + std::env::var("WAYLAND_DISPLAY").ok().map(|_| 1).unwrap_or(0);
    DiagnosticCheck {
        id: "displays".into(),
        title: "Displays".into(),
        status: if count == 0 { CheckStatus::Warning } else { CheckStatus::Ok },
        summary: if count == 0 {
            "No display server is visible to this process".into()
        } else {
            "A display is available. On macOS, banners appear on the display with the menu bar.".into()
        },
        why: "With several displays, macOS shows banners only on the one that owns the menu bar.".into(),
        steps: if count == 0 {
            vec!["Run the lab from a graphical session.".into()]
        } else {
            Vec::new()
        },
        actions: Vec::new(),
        evidence: vec![
            format!("DISPLAY={}", std::env::var("DISPLAY").unwrap_or_else(|_| "unset".into())),
            format!(
                "WAYLAND_DISPLAY={}",
                std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "unset".into())
            ),
        ],
        affects_banners: count == 0,
        acknowledgeable: false,
    }
}

fn level_check(template: Option<&Template>) -> DiagnosticCheck {
    let mut check = DiagnosticCheck {
        id: "level".into(),
        title: "Template interruption level".into(),
        status: CheckStatus::Ok,
        summary: "Current template uses a level that shows banners".into(),
        why: String::new(),
        steps: Vec::new(),
        actions: Vec::new(),
        evidence: Vec::new(),
        affects_banners: true,
        acknowledgeable: false,
    };
    let Some(template) = template else {
        check.status = CheckStatus::Info;
        check.summary = "No template selected".into();
        return check;
    };
    match template.level {
        Level::Passive => {
            check.status = CheckStatus::Warning;
            check.summary = format!("“{}” is Passive. Passive notifications never show a banner.", template.name);
            check.steps = vec!["Set Interruption to Active in the template.".into()];
        }
        Level::TimeSensitive | Level::Critical => {
            check.status = CheckStatus::Info;
            check.summary = format!(
                "“{}” is {}. This build delivers it as Active.",
                template.name,
                template.level.label()
            );
            check.why = "Time Sensitive and Critical need Apple-issued entitlements. Without them they will not break through Focus.".into();
        }
        Level::Active => {}
    }
    check
}

fn sound_check() -> DiagnosticCheck {
    DiagnosticCheck {
        id: "sound".into(),
        title: "Sound".into(),
        status: CheckStatus::Info,
        summary: "Sound preview uses the host. Alert volume is a macOS setting.".into(),
        why: "macOS has a separate alert volume. If it is 0, notification sounds stay silent while media still plays.".into(),
        steps: vec!["Preview the template sound, and check the host output volume.".into()],
        actions: Vec::new(),
        evidence: Vec::new(),
        affects_banners: false,
        acknowledgeable: false,
    }
}

fn quiet_delivery_check(template: Option<&Template>) -> DiagnosticCheck {
    let quiet = template.is_some_and(|template| template.level == Level::Passive);
    DiagnosticCheck {
        id: "center".into(),
        title: "Notification Center listing".into(),
        status: CheckStatus::Ok,
        summary: if quiet {
            "This template is quiet. It is still listed in the lab's Notification Center.".into()
        } else {
            "Sent notifications are listed in the lab's Notification Center.".into()
        },
        why: "On macOS, Show in Notification Center decides whether a missed banner remains listed. The lab keeps its own delivered list on every host.".into(),
        steps: Vec::new(),
        actions: Vec::new(),
        evidence: Vec::new(),
        affects_banners: false,
        acknowledgeable: false,
    }
}

fn platform_notes() -> DiagnosticCheck {
    DiagnosticCheck {
        id: "platform".into(),
        title: "Platform limits".into(),
        status: CheckStatus::Info,
        summary: "The intended rich target is macOS UserNotifications".into(),
        why: "Subtitle, interruption level, thread grouping, attachments, inline reply, custom dismiss, and the Dock badge are modeled in the template and the Swift snippet. This host posts the fields its notification API accepts, and the activity log records the rest.".into(),
        steps: Vec::new(),
        actions: Vec::new(),
        evidence: Vec::new(),
        affects_banners: false,
        acknowledgeable: false,
    }
}

pub fn restart_notification_center() -> String {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("killall").arg("NotificationCenter").spawn();
        "killall NotificationCenter".into()
    } else {
        "Restarting Notification Center is a macOS recovery step. This host has no NotificationCenter process.".into()
    }
}
