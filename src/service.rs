use crate::model::{
    ClickAction, DeliveredItem, EventKind, LogEvent, PendingItem, SoundChoice, Template,
};
use chrono::{Duration, Local};
use std::collections::HashMap;
use uuid::Uuid;

/// One notification the host should present.
#[derive(Debug, Clone)]
pub struct PostRequest {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    pub actions: Vec<(String, String)>,
    pub template: Template,
}

#[derive(Debug, Default)]
pub struct LabService {
    pub events: Vec<LogEvent>,
    pub delivered: Vec<DeliveredItem>,
    pub pending: Vec<PendingItem>,
    pub badge: i32,
    pub last_error: Option<String>,
    pub permission: Permission,
    scheduled: HashMap<String, PendingItem>,
    adhoc_names: HashMap<Uuid, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Unknown,
    Available,
    Unavailable,
}

impl Default for Permission {
    fn default() -> Self {
        Self::Unknown
    }
}

impl LabService {
    pub fn log(&mut self, kind: EventKind, title: impl Into<String>, detail: impl Into<String>) -> LogEvent {
        let mut event = LogEvent::new(kind, title);
        event.detail = detail.into();
        self.insert(event.clone());
        event
    }

    pub fn log_for(
        &mut self,
        kind: EventKind,
        title: impl Into<String>,
        detail: impl Into<String>,
        template: &Template,
        notification_id: impl Into<String>,
    ) -> LogEvent {
        let mut event = LogEvent::new(kind, title);
        event.detail = detail.into();
        event.template_id = Some(template.id);
        event.template_name = template.name.clone();
        event.notification_id = notification_id.into();
        self.insert(event.clone());
        event
    }

    pub fn insert(&mut self, event: LogEvent) {
        if event.kind == EventKind::Error {
            self.last_error = Some(event.title.clone());
        }
        self.events.insert(0, event);
        if self.events.len() > 1000 {
            self.events.truncate(1000);
        }
    }

    pub fn clear_log(&mut self, template: Option<Uuid>) {
        match template {
            Some(id) => self.events.retain(|event| event.template_id != Some(id)),
            None => self.events.clear(),
        }
        self.last_error = None;
    }

    pub fn remember_adhoc(&mut self, template: &Template) {
        self.adhoc_names.insert(template.id, template.name.clone());
    }

    pub fn template_name(&self, id: Option<Uuid>, library: &[Template]) -> String {
        let Some(id) = id else { return String::new() };
        library
            .iter()
            .find(|template| template.id == id)
            .map(|template| template.name.clone())
            .or_else(|| self.adhoc_names.get(&id).cloned())
            .unwrap_or_default()
    }

    /// Queue or immediately prepare posts for a template. Returns identifiers and posts that are due now.
    pub fn send(&mut self, template: &Template, source: &str) -> (Vec<String>, Vec<PostRequest>) {
        let count = template.repeat_count.max(1);
        let mut ids = Vec::new();
        let mut due = Vec::new();
        for index in 0..count {
            let id = if template.group_id.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                template.group_id.clone()
            };
            let interval = template.delay + f64::from(index) * 0.4;
            let suffix = if count > 1 {
                format!(" ({}/{})", index + 1, count)
            } else {
                String::new()
            };
            if interval > 0.0 {
                let fire_at = Local::now() + Duration::milliseconds((interval * 1000.0) as i64);
                let pending = PendingItem {
                    id: id.clone(),
                    title: template.title.clone(),
                    fire_at,
                    interval,
                    template_id: Some(template.id),
                    template_name: template.name.clone(),
                };
                self.scheduled.insert(id.clone(), pending.clone());
                self.pending.retain(|item| item.id != id);
                self.pending.push(pending);
                self.pending.sort_by_key(|item| item.fire_at);
                self.log_for(
                    EventKind::Scheduled,
                    format!("Scheduled “{}”{suffix}", template.title),
                    format!("fires in {interval:.1}s"),
                    template,
                    id.clone(),
                );
            } else {
                self.log_for(
                    EventKind::Sent,
                    format!("Sent “{}”{suffix}", template.title),
                    source,
                    template,
                    id.clone(),
                );
                due.push(post_request(template, &id));
                self.mark_delivered(template, &id);
            }
            ids.push(id);
        }
        if template.badge_enabled {
            self.badge = template.badge;
        }
        (ids, due)
    }

    /// Move due scheduled notifications into the delivered list.
    pub fn take_due(&mut self) -> Vec<(PendingItem, Template)> {
        let now = Local::now();
        let due: Vec<PendingItem> = self
            .pending
            .iter()
            .filter(|item| item.fire_at <= now)
            .cloned()
            .collect();
        let mut ready = Vec::new();
        for item in due {
            self.pending.retain(|pending| pending.id != item.id);
            self.scheduled.remove(&item.id);
            ready.push(item);
        }
        ready.into_iter().map(|item| {
            let mut template = Template::default();
            template.id = item.template_id.unwrap_or_else(Uuid::new_v4);
            template.name = item.template_name.clone();
            template.title = item.title.clone();
            (item, template)
        }).collect()
    }

    pub fn mark_delivered(&mut self, template: &Template, id: &str) {
        self.delivered.retain(|item| item.id != id);
        self.delivered.insert(
            0,
            DeliveredItem {
                id: id.to_string(),
                title: if template.title.is_empty() {
                    crate::APP_NAME.into()
                } else {
                    template.title.clone()
                },
                subtitle: template.subtitle.clone(),
                body: template.message.clone(),
                thread: template.thread_id.clone(),
                category: template.category_signature(),
                at: Local::now(),
            },
        );
    }

    pub fn remove(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        self.delivered.retain(|item| !ids.iter().any(|id| id == &item.id));
        self.log(
            EventKind::Removed,
            if ids.len() == 1 {
                "Removed notification".into()
            } else {
                format!("Removed {} notifications", ids.len())
            },
            ids.first().cloned().unwrap_or_default(),
        );
    }

    pub fn remove_all_delivered(&mut self) {
        self.delivered.clear();
        self.log(EventKind::Removed, "Removed all delivered notifications", "");
    }

    pub fn cancel(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        self.pending.retain(|item| !ids.iter().any(|id| id == &item.id));
        for id in ids {
            self.scheduled.remove(id);
        }
        self.log(
            EventKind::Removed,
            if ids.len() == 1 {
                "Cancelled scheduled notification".into()
            } else {
                format!("Cancelled {} scheduled", ids.len())
            },
            "",
        );
    }

    pub fn cancel_all(&mut self) {
        self.pending.clear();
        self.scheduled.clear();
        self.log(EventKind::Removed, "Cancelled all scheduled notifications", "");
    }

    pub fn set_badge(&mut self, count: i32) {
        self.badge = count.max(0);
        self.log(
            EventKind::Info,
            if count == 0 {
                "Cleared badge".into()
            } else {
                format!("Set badge to {count}")
            },
            host_badge_note(),
        );
    }
}

pub fn post_request(template: &Template, id: &str) -> PostRequest {
    let mut body = template.message.clone();
    if !template.subtitle.is_empty() {
        // Host notification APIs used here expose title and body. Keep the subtitle visible.
        body = if body.is_empty() {
            template.subtitle.clone()
        } else {
            format!("{}\n{}", template.subtitle, body)
        };
    }
    let mut actions = Vec::new();
    if template.actions_enabled {
        for (index, action) in template.actions.iter().take(4).enumerate() {
            if !action.title.trim().is_empty() {
                actions.push((format!("action.{index}"), action.title.clone()));
            }
        }
    }
    if template.reply_enabled {
        actions.push(("reply".into(), template.reply_button_title.clone()));
    }
    PostRequest {
        id: id.to_string(),
        title: if template.title.is_empty() {
            crate::APP_NAME.into()
        } else {
            template.title.clone()
        },
        subtitle: template.subtitle.clone(),
        body,
        actions,
        template: template.clone(),
    }
}

pub fn host_badge_note() -> &'static str {
    if cfg!(target_os = "macos") {
        "Dock badge is recorded by the lab. A signed macOS build can also set the Dock tile."
    } else {
        "This host has no Dock badge. The lab records the value the template asked for."
    }
}

pub fn preview_sound(name: &str) {
    if name == SoundChoice::NONE {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("afplay")
            .arg(format!("/System/Library/Sounds/{name}.aiff"))
            .spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        let _ = std::process::Command::new("sh")
            .args(["-c", "printf '\\a'"])
            .spawn();
    }
}

pub fn open_target(action: ClickAction, template: &Template) -> Result<String, String> {
    match action {
        ClickAction::None => Ok("no click action".into()),
        ClickAction::OpenUrl => {
            open_url(&template.url)?;
            Ok(format!("open {}", template.url))
        }
        ClickAction::ActivateApp => {
            activate_app(&template.bundle_id)?;
            Ok(format!("activate {}", template.bundle_id))
        }
        ClickAction::RunCommand => Ok(format!("$ {}", template.command)),
    }
}

fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file://")) {
        return Err(format!("Invalid URL {url}"));
    }
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn activate_app(bundle: &str) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .args(["-b", bundle])
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    } else {
        Err(format!(
            "Activating {bundle} needs a macOS bundle identifier. This host cannot launch apps that way."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immediate_send_records_delivery() {
        let mut service = LabService::default();
        let template = Template::default();
        let (ids, due) = service.send(&template, "");
        assert_eq!(ids.len(), 1);
        assert_eq!(due.len(), 1);
        assert_eq!(service.delivered.len(), 1);
    }
}
