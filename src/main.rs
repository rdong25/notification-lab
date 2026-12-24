mod text_field;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use chrono::Local;
use gpui::{
    App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, KeyBinding, QuitMode,
    SharedString, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div, prelude::*,
    px, rgb, size,
};
use gpui_platform::application;
use notification_lab::cli::{Request, Response};
use notification_lab::diagnostics::{CheckStatus, Diagnostics};
use notification_lab::model::{
    ActionButton, Appearance, ClickAction, EventKind, Level, Prefs, SoundChoice, Template,
    load_prefs, load_templates, save_prefs, save_templates,
};
use notification_lab::service::{LabService, Permission, open_target, preview_sound};
use notification_lab::{APP_ID, APP_NAME, VERSION};
use text_field::TextField;
use uuid::Uuid;

actions!(
    lab,
    [
        SendCurrent,
        OpenPalette,
        ClosePalette,
        NewTemplate,
        DuplicateTemplate,
        ToggleInspector,
        ToggleHistory,
        ShowActivity,
        ShowCenter,
        ShowScheduled,
        ShowDiagnostics,
        RunDiagnostics,
        CopySnippet,
        ClearLog,
        RemoveAll,
        OpenSettings,
        QuitApp
    ]
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Template(Uuid),
    Activity,
    Center,
    Scheduled,
    Diagnostics,
}

struct Fields {
    name: Entity<TextField>,
    title: Entity<TextField>,
    subtitle: Entity<TextField>,
    message: Entity<TextField>,
    group: Entity<TextField>,
    thread: Entity<TextField>,
    url: Entity<TextField>,
    bundle: Entity<TextField>,
    command: Entity<TextField>,
    reply_button: Entity<TextField>,
    reply_placeholder: Entity<TextField>,
    image: Entity<TextField>,
    filter: Entity<TextField>,
    palette: Entity<TextField>,
    bound: Option<Uuid>,
}

struct Lab {
    templates: Vec<Template>,
    view: View,
    service: LabService,
    diagnostics: Diagnostics,
    prefs: Prefs,
    fields: Fields,
    show_inspector: bool,
    show_history: bool,
    show_palette: bool,
    show_settings: bool,
    palette_index: usize,
    history_filter: HistoryFilter,
    activity_query: String,
    selected_event: Option<Uuid>,
    banner_hover: bool,
    guide: Option<usize>,
    test_waiting: bool,
    status: SharedString,
    focus: FocusHandle,
    cli_rx: Receiver<Incoming>,
    persistence: bool,
    expanded: Option<String>,
}

struct Incoming {
    request: Request,
    reply: Sender<Response>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HistoryFilter {
    All,
    Interactions,
    Errors,
}

impl Lab {
    fn new(window: &mut Window, cx: &mut Context<Self>, cli_rx: Receiver<Incoming>, screenshot: bool) -> Self {
        let mut prefs = if screenshot { Prefs::default() } else { load_prefs() };
        if let Ok(appearance) = std::env::var("NOTIFLAB_APPEARANCE") {
            prefs.appearance = if appearance == "light" { Appearance::Light } else { Appearance::Dark };
        }
        let templates = if screenshot {
            Template::defaults()
        } else {
            load_templates().unwrap_or_else(Template::defaults)
        };
        let first = templates.first().map(|template| template.id);
        let fields = Fields {
            name: field(cx, "Template name", ""),
            title: field(cx, "Title", ""),
            subtitle: field(cx, "Optional subtitle", ""),
            message: field(cx, "Body", ""),
            group: field(cx, "auto", ""),
            thread: field(cx, "none", ""),
            url: field(cx, "https://", ""),
            bundle: field(cx, "com.apple.Safari", ""),
            command: field(cx, "shell command", ""),
            reply_button: field(cx, "Reply", ""),
            reply_placeholder: field(cx, "Placeholder", ""),
            image: field(cx, "Image path", ""),
            filter: field(cx, "Filter templates", ""),
            palette: field(cx, "Run a command or jump to a template", ""),
            bound: None,
        };
        let mut lab = Self {
            templates,
            view: first.map(View::Template).unwrap_or(View::Activity),
            service: LabService::default(),
            diagnostics: Diagnostics::default(),
            prefs,
            fields,
            show_inspector: true,
            show_history: true,
            show_palette: false,
            show_settings: false,
            palette_index: 0,
            history_filter: HistoryFilter::All,
            activity_query: String::new(),
            selected_event: None,
            banner_hover: false,
            guide: None,
            test_waiting: false,
            status: "Ready".into(),
            focus: cx.focus_handle(),
            cli_rx,
            persistence: !screenshot,
            expanded: None,
        };
        lab.sync_fields(cx);
        lab.diagnostics.acknowledged = lab.prefs.acknowledged.clone();
        let current = lab.current().cloned();
        lab.diagnostics.run(&lab.service, current.as_ref());
        if screenshot {
            lab.seed_demo();
            match std::env::var("NOTIFLAB_SCENE").unwrap_or_default().as_str() {
                "palette" => {
                    if let Some(template) = lab.templates.get(2) {
                        lab.view = View::Template(template.id);
                    }
                    lab.show_palette = true;
                    lab.fields.palette.update(cx, |field, cx| field.set_text("send", cx));
                }
                "activity" => lab.view = View::Activity,
                "diagnostics" | "guide" => lab.view = View::Diagnostics,
                "settings" => lab.show_settings = true,
                _ => {
                    if let Some(template) = lab.templates.get(2) {
                        lab.view = View::Template(template.id);
                    }
                }
            }
            if std::env::var("NOTIFLAB_SCENE").ok().as_deref() == Some("guide") {
                lab.guide = Some(0);
                lab.view = View::Diagnostics;
            }
            lab.sync_fields(cx);
        }
        window.focus(&lab.focus, cx);
        lab
    }

    fn current(&self) -> Option<&Template> {
        match self.view {
            View::Template(id) => self.templates.iter().find(|template| template.id == id),
            _ => None,
        }
    }

    fn current_mut(&mut self) -> Option<&mut Template> {
        match self.view {
            View::Template(id) => self.templates.iter_mut().find(|template| template.id == id),
            _ => None,
        }
    }

    fn sync_fields(&mut self, cx: &mut Context<Self>) {
        let Some(template) = self.current().cloned() else { return };
        if self.fields.bound == Some(template.id) {
            return;
        }
        self.fields.bound = Some(template.id);
        set(&self.fields.name, &template.name, cx);
        set(&self.fields.title, &template.title, cx);
        set(&self.fields.subtitle, &template.subtitle, cx);
        set(&self.fields.message, &template.message, cx);
        set(&self.fields.group, &template.group_id, cx);
        set(&self.fields.thread, &template.thread_id, cx);
        set(&self.fields.url, &template.url, cx);
        set(&self.fields.bundle, &template.bundle_id, cx);
        set(&self.fields.command, &template.command, cx);
        set(&self.fields.reply_button, &template.reply_button_title, cx);
        set(&self.fields.reply_placeholder, &template.reply_placeholder, cx);
        set(&self.fields.image, template.image_path.clone().unwrap_or_default().as_str(), cx);
    }

    fn pull_fields(&mut self, cx: &mut Context<Self>) {
        let name = self.fields.name.read(cx).text();
        let title = self.fields.title.read(cx).text();
        let subtitle = self.fields.subtitle.read(cx).text();
        let message = self.fields.message.read(cx).text();
        let group = self.fields.group.read(cx).text();
        let thread = self.fields.thread.read(cx).text();
        let url = self.fields.url.read(cx).text();
        let bundle = self.fields.bundle.read(cx).text();
        let command = self.fields.command.read(cx).text();
        let reply_button = self.fields.reply_button.read(cx).text();
        let reply_placeholder = self.fields.reply_placeholder.read(cx).text();
        let image = self.fields.image.read(cx).text();
        if let Some(template) = self.current_mut() {
            template.name = name;
            template.title = title;
            template.subtitle = subtitle;
            template.message = message;
            template.group_id = group;
            template.thread_id = thread;
            template.url = url;
            template.bundle_id = bundle;
            template.command = command;
            template.reply_button_title = reply_button;
            template.reply_placeholder = reply_placeholder;
            template.image_path = if image.trim().is_empty() { None } else { Some(image) };
        }
    }

    fn persist(&self) {
        if self.persistence {
            let _ = save_templates(&self.templates);
            save_prefs(&self.prefs);
        }
    }

    fn send_current(&mut self, cx: &mut Context<Self>) {
        self.pull_fields(cx);
        let Some(template) = self.current().cloned() else {
            self.service.log(EventKind::Info, "Select a template to send", "");
            return;
        };
        self.dispatch_send(template, "", cx);
    }

    fn dispatch_send(&mut self, template: Template, source: &str, cx: &mut Context<Self>) {
        if let Some(blocker) = self.diagnostics.blockers().first() {
            self.service.log_for(
                EventKind::Warning,
                format!("Banner will probably be hidden: {}", blocker.title),
                blocker.summary.clone(),
                &template,
                "",
            );
        }
        let (_ids, due) = self.service.send(&template, source);
        for post in due {
            present(cx, &post);
        }
        self.service.permission = Permission::Available;
        self.status = format!("Sent {}", template.name).into();
        self.persist();
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.pull_fields(cx);
        let due = self.service.take_due();
        for (item, mut template) in due {
            if let Some(found) = self.templates.iter().find(|candidate| Some(candidate.id) == item.template_id) {
                template = found.clone();
            }
            template.title = item.title.clone();
            self.service.mark_delivered(&template, &item.id);
            self.service.log_for(EventKind::Delivered, "Delivered scheduled notification", "", &template, item.id.clone());
            present(cx, &notification_lab::service::post_request(&template, &item.id));
        }
        while let Ok(incoming) = self.cli_rx.try_recv() {
            let payload = self.handle_cli(&incoming.request, cx);
            let _ = incoming.reply.send(Response {
                id: incoming.request.id,
                payload,
                final_response: true,
            });
        }
        cx.notify();
    }

    fn handle_cli(&mut self, request: &Request, cx: &mut Context<Self>) -> serde_json::Value {
        match request.command.as_str() {
            "ping" => serde_json::json!({"version": VERSION, "app": APP_NAME}),
            "templates" => serde_json::json!({
                "templates": self.templates.iter().map(|template| serde_json::json!({
                    "name": template.name,
                    "title": template.title,
                    "traits": template.traits().join(" "),
                })).collect::<Vec<_>>()
            }),
            "template" => {
                let name = request.options.get("name").and_then(|value| value.as_str()).unwrap_or("");
                match find_template(&self.templates, name) {
                    Some(template) => serde_json::json!({"template": template}),
                    None => serde_json::json!({"error": format!("No template named “{name}”.")}),
                }
            }
            "send" => self.cli_send(&request.options, cx),
            "snippet" => {
                let template = self.cli_template(&request.options);
                match template {
                    Ok(template) => serde_json::json!({"snippet": template.swift_snippet()}),
                    Err(error) => serde_json::json!({"error": error}),
                }
            }
            "delivered" | "list" => serde_json::json!({"delivered": self.service.delivered}),
            "pending" => serde_json::json!({
                "pending": self.service.pending.iter().map(|item| serde_json::json!({
                    "id": item.id,
                    "title": item.title,
                    "remaining": (item.fire_at - Local::now()).num_milliseconds() as f64 / 1000.0,
                })).collect::<Vec<_>>()
            }),
            "remove" => {
                if request.options.get("all").and_then(|value| value.as_bool()) == Some(true) {
                    self.service.remove_all_delivered();
                } else {
                    let ids = string_list(&request.options, "ids");
                    self.service.remove(&ids);
                }
                serde_json::json!({"ok": true})
            }
            "cancel" => {
                if request.options.get("all").and_then(|value| value.as_bool()) == Some(true) {
                    self.service.cancel_all();
                } else {
                    self.service.cancel(&string_list(&request.options, "ids"));
                }
                serde_json::json!({"ok": true})
            }
            "badge" => {
                let count = request.options.get("count").and_then(|value| value.as_i64()).unwrap_or(0) as i32;
                self.service.set_badge(count);
                serde_json::json!({"ok": true})
            }
            "log" => {
                let limit = request.options.get("limit").and_then(|value| value.as_u64()).unwrap_or(30) as usize;
                let events: Vec<_> = self.service.events.iter().take(limit).rev().map(|event| serde_json::json!({
                    "time": event.at.to_rfc3339(),
                    "kind": event.kind.raw(),
                    "title": event.title,
                    "detail": event.detail,
                    "template": event.template_name,
                    "id": event.notification_id,
                })).collect();
                serde_json::json!({"events": events})
            }
            "status" => serde_json::json!({
                "version": VERSION,
                "app": APP_NAME,
                "platform": std::env::consts::OS,
                "delivered": self.service.delivered.len(),
                "pending": self.service.pending.len(),
                "badge": self.service.badge,
                "blockers": self.diagnostics.blockers().iter().map(|check| check.title.clone()).collect::<Vec<_>>(),
            }),
            "diagnose" => {
                let current = self.current().cloned();
                self.diagnostics.run(&self.service, current.as_ref());
                serde_json::json!({
                    "checks": self.diagnostics.checks,
                    "blockers": self.diagnostics.blockers().iter().map(|check| check.id.clone()).collect::<Vec<_>>(),
                })
            }
            "test" => {
                self.send_test(cx);
                serde_json::json!({"ok": true, "display": "main display"})
            }
            "restart-nc" => {
                let detail = notification_lab::diagnostics::restart_notification_center();
                self.service.log(EventKind::Info, "Restart Notification Center", detail);
                serde_json::json!({"ok": true})
            }
            "open" => {
                if let Some(name) = request.options.get("template").and_then(|value| value.as_str()) {
                    if let Some(template) = find_template(&self.templates, name) {
                        self.view = View::Template(template.id);
                        self.fields.bound = None;
                    }
                }
                if let Some(view) = request.options.get("view").and_then(|value| value.as_str()) {
                    self.view = match view {
                        "activity" => View::Activity,
                        "delivered" => View::Center,
                        "scheduled" => View::Scheduled,
                        "diagnostics" => View::Diagnostics,
                        _ => self.view,
                    };
                }
                serde_json::json!({"ok": true})
            }
            other => serde_json::json!({"error": format!("Unknown command “{other}”.")}),
        }
    }

    fn cli_send(&mut self, options: &serde_json::Value, cx: &mut Context<Self>) -> serde_json::Value {
        match self.cli_template(options) {
            Ok(template) => {
                self.service.remember_adhoc(&template);
                let (ids, due) = self.service.send(&template, "via notiflab");
                for post in due {
                    present(cx, &post);
                }
                serde_json::json!({
                    "ids": ids,
                    "scheduled": template.delay > 0.0,
                    "warnings": self.diagnostics.blockers().iter().map(|check| format!("{}: {}", check.title, check.summary)).collect::<Vec<_>>(),
                })
            }
            Err(error) => serde_json::json!({"error": error}),
        }
    }

    fn cli_template(&self, options: &serde_json::Value) -> Result<Template, String> {
        let mut template = if let Some(name) = options.get("template").and_then(|value| value.as_str()) {
            find_template(&self.templates, name)
                .cloned()
                .ok_or_else(|| format!("No template named “{name}”."))?
        } else {
            let mut template = Template::default();
            template.name = "notiflab".into();
            template.symbol = "terminal".into();
            template.title.clear();
            template.subtitle.clear();
            template.message.clear();
            template.actions_enabled = false;
            template.actions.clear();
            template.report_dismiss = options.get("wait").and_then(|value| value.as_bool()).unwrap_or(false);
            template
        };
        if let Some(value) = options.get("title").and_then(|value| value.as_str()) { template.title = value.into(); }
        if let Some(value) = options.get("subtitle").and_then(|value| value.as_str()) { template.subtitle = value.into(); }
        if let Some(value) = options.get("message").and_then(|value| value.as_str()) { template.message = value.into(); }
        if let Some(value) = options.get("sound").and_then(|value| value.as_str()) { template.sound = value.into(); }
        if let Some(value) = options.get("level").and_then(|value| value.as_str()) {
            template.level = Level::parse(value).ok_or_else(|| format!("Unknown level “{value}”."))?;
        }
        if let Some(value) = options.get("group").and_then(|value| value.as_str()) { template.group_id = value.into(); }
        if let Some(value) = options.get("thread").and_then(|value| value.as_str()) { template.thread_id = value.into(); }
        if let Some(value) = options.get("delay").and_then(|value| value.as_f64()) { template.delay = value.max(0.0); }
        if let Some(value) = options.get("repeat").and_then(|value| value.as_i64()) { template.repeat_count = value.clamp(1, 50) as i32; }
        if let Some(value) = options.get("badge").and_then(|value| value.as_i64()) {
            template.badge_enabled = true;
            template.badge = value as i32;
        }
        if let Some(value) = options.get("open").and_then(|value| value.as_str()) {
            template.click_action = ClickAction::OpenUrl;
            template.url = value.into();
        }
        if let Some(value) = options.get("activate").and_then(|value| value.as_str()) {
            template.click_action = ClickAction::ActivateApp;
            template.bundle_id = value.into();
        }
        if let Some(value) = options.get("exec").and_then(|value| value.as_str()) {
            template.click_action = ClickAction::RunCommand;
            template.command = value.into();
        }
        if template.title.is_empty() && template.message.is_empty() && options.get("template").is_none() {
            return Err("Nothing to send. Give at least --title or --message.".into());
        }
        Ok(template)
    }

    fn send_test(&mut self, cx: &mut Context<Self>) {
        let mut template = Template::default();
        template.name = "Diagnostics".into();
        template.title = "Test banner".into();
        template.subtitle = APP_NAME.into();
        template.message = "If you can see this, banners are working.".into();
        template.report_dismiss = false;
        self.test_waiting = true;
        self.guide = None;
        self.view = View::Diagnostics;
        self.dispatch_send(template, "test", cx);
    }

    fn seed_demo(&mut self) {
        let templates = self.templates.clone();
        if templates.len() < 4 { return; }
        let samples = [
            (EventKind::Sent, format!("Sent “{}”", templates[0].title), templates[0].id, templates[0].name.clone()),
            (EventKind::Clicked, format!("Clicked “{}”", templates[0].title), templates[0].id, templates[0].name.clone()),
            (EventKind::Reply, "Reply".into(), templates[3].id, templates[3].name.clone()),
            (EventKind::Action, "Pressed “Join”".into(), templates[2].id, templates[2].name.clone()),
        ];
        for (kind, title, id, name) in samples {
            let mut event = notification_lab::model::LogEvent::new(kind, title);
            event.template_id = Some(id);
            event.template_name = name;
            event.notification_id = Uuid::new_v4().to_string();
            self.service.insert(event);
        }
    }
}

impl Focusable for Lab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn field(cx: &mut Context<Lab>, placeholder: &str, value: &str) -> Entity<TextField> {
    let placeholder = placeholder.to_string();
    let value = value.to_string();
    cx.new(|cx| TextField::new(cx, placeholder, value))
}

fn set(field: &Entity<TextField>, value: &str, cx: &mut Context<Lab>) {
    let value = value.to_string();
    field.update(cx, |field, cx| field.set_text(value, cx));
}

fn present(cx: &mut Context<Lab>, post: &notification_lab::service::PostRequest) {
    cx.show_system_notification(gpui::SystemNotification {
        tag: post.id.clone().into(),
        title: post.title.clone().into(),
        body: post.body.clone().into(),
        actions: post.actions.iter().map(|(id, label)| gpui::SystemNotificationAction {
            id: id.clone().into(),
            label: label.clone().into(),
        }).collect(),
    });
}

fn find_template<'a>(templates: &'a [Template], name: &str) -> Option<&'a Template> {
    let needle = name.to_ascii_lowercase();
    templates.iter().find(|template| template.name.eq_ignore_ascii_case(name))
        .or_else(|| templates.iter().find(|template| template.name.to_ascii_lowercase().starts_with(&needle)))
}

fn string_list(options: &serde_json::Value, key: &str) -> Vec<String> {
    options.get(key).and_then(|value| value.as_array()).map(|items| {
        items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect()
    }).unwrap_or_default()
}

#[derive(Clone, Copy)]
struct Theme {
    bg: u32,
    rail: u32,
    surface: u32,
    raised: u32,
    line: u32,
    text: u32,
    muted: u32,
    faint: u32,
    accent: u32,
    accent_ink: u32,
    danger: u32,
    warn: u32,
    ok: u32,
}

impl Theme {
    fn from(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Dark => Self {
                bg: 0x07090d,
                rail: 0x0c1016,
                surface: 0x121821,
                raised: 0x1a2230,
                line: 0x2a3548,
                text: 0xf4f7fb,
                muted: 0x93a0b5,
                faint: 0x66758c,
                accent: 0x5eead4,
                accent_ink: 0x042f2e,
                danger: 0xfb7185,
                warn: 0xfbbf24,
                ok: 0x34d399,
            },
            Appearance::Light => Self {
                bg: 0xf3f0e8,
                rail: 0xe9e4d8,
                surface: 0xfffcf7,
                raised: 0xffffff,
                line: 0xd9d1c3,
                text: 0x1b1a17,
                muted: 0x5e584e,
                faint: 0x8a8175,
                accent: 0x0f766e,
                accent_ink: 0xf4fffc,
                danger: 0xbe123c,
                warn: 0xb45309,
                ok: 0x047857,
            },
        }
    }
}

impl Render for Lab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fields(cx);
        let theme = Theme::from(self.prefs.appearance);
        let filter = self.fields.filter.read(cx).text().to_ascii_lowercase();

        div()
            .id("lab")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.bg))
            .text_color(rgb(theme.text))
            .font_family("Inter")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SendCurrent, _, cx| this.send_current(cx)))
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                this.show_palette = true;
                let handle = this.fields.palette.read(cx).focus_handle.clone();
                window.focus(&handle, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ClosePalette, _, cx| {
                this.show_palette = false;
                this.show_settings = false;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowActivity, _, cx| { this.view = View::Activity; cx.notify(); }))
            .on_action(cx.listener(|this, _: &ShowCenter, _, cx| { this.view = View::Center; cx.notify(); }))
            .on_action(cx.listener(|this, _: &ShowScheduled, _, cx| { this.view = View::Scheduled; cx.notify(); }))
            .on_action(cx.listener(|this, _: &ShowDiagnostics, _, cx| { this.view = View::Diagnostics; cx.notify(); }))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| { this.show_inspector = !this.show_inspector; cx.notify(); }))
            .on_action(cx.listener(|this, _: &ToggleHistory, _, cx| { this.show_history = !this.show_history; cx.notify(); }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| { this.show_settings = true; cx.notify(); }))
            .on_action(cx.listener(|this, _: &RunDiagnostics, _, cx| {
                this.view = View::Diagnostics;
                let current = this.current().cloned();
                this.diagnostics.run(&this.service, current.as_ref());
                cx.notify();
            }))
            .child(self.top_bar(theme, cx))
            .when(!self.prefs.cli_banner_dismissed, |this| this.child(self.cli_banner(theme, cx)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.rail(theme, &filter, cx))
                    .child(self.stage(theme, window, cx))
                    .when(self.show_inspector, |this| this.child(self.inspector(theme, cx))),
            )
            .child(self.status_bar(theme, cx))
            .when(self.show_palette, |this| this.child(self.palette(theme, cx)))
            .when(self.show_settings, |this| this.child(self.settings(theme, cx)))
    }
}

impl Lab {
    fn top_bar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let appearance = self.prefs.appearance;
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .h(px(58.))
            .border_b_1()
            .border_color(rgb(theme.line))
            .bg(rgb(theme.rail))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(rgb(theme.accent)))
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("NOTIFICATION LAB"))
                    .child(div().text_xs().text_color(rgb(theme.faint)).child(VERSION)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("open-palette")
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .text_sm()
                    .text_color(rgb(theme.muted))
                    .cursor_pointer()
                    .hover(|style| style.border_color(rgb(theme.accent)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_palette = true;
                        let handle = this.fields.palette.read(cx).focus_handle.clone();
                        window.focus(&handle, cx);
                        cx.notify();
                    }))
                    .child(if cfg!(target_os = "macos") { "Jump or run    ⌘K" } else { "Jump or run    Ctrl+K" }),
            )
            .child(
                chip(theme, if appearance == Appearance::Dark { "Light" } else { "Dark" })
                    .id("appearance")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.prefs.appearance = if this.prefs.appearance == Appearance::Dark {
                            Appearance::Light
                        } else {
                            Appearance::Dark
                        };
                        this.persist();
                        cx.notify();
                    })),
            )
            .child(
                chip(theme, "Settings")
                    .id("settings")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings = true;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("send")
                    .px_4()
                    .py_1()
                    .rounded_full()
                    .bg(rgb(theme.accent))
                    .text_color(rgb(theme.accent_ink))
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.88))
                    .on_click(cx.listener(|this, _, _, cx| this.send_current(cx)))
                    .child("Send"),
            )
    }

    fn cli_banner(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .h(px(36.))
            .bg(rgb(theme.surface))
            .border_b_1()
            .border_color(rgb(theme.line))
            .child(div().text_sm().child("Use the lab from a terminal"))
            .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.muted)).child("notiflab send -t \"Done\""))
            .child(div().flex_1())
            .child(
                chip(theme, "Install notiflab")
                    .id("install-cli")
                    .on_click(cx.listener(|this, _, _, cx| {
                        match install_cli() {
                            Ok(path) => {
                                this.service.log(EventKind::Info, "Installed command-line tool", path);
                            }
                            Err(error) => {
                                this.service.log(EventKind::Error, "Could not install notiflab", error);
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(
                chip(theme, "Hide")
                    .id("hide-cli")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.prefs.cli_banner_dismissed = true;
                        this.persist();
                        cx.notify();
                    })),
            )
    }

    fn rail(&self, theme: Theme, filter: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let destinations = [
            ("Activity", View::Activity, self.service.events.len()),
            ("Center", View::Center, self.service.delivered.len()),
            ("Schedule", View::Scheduled, self.service.pending.len()),
            ("Health", View::Diagnostics, self.diagnostics.issue_count()),
        ];
        div()
            .w(px(248.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.rail))
            .border_r_1()
            .border_color(rgb(theme.line))
            .child(div().px_3().pt_3().pb_1().text_xs().text_color(rgb(theme.faint)).child("SESSION"))
            .children(destinations.into_iter().map(|(label, view, count)| {
                let selected = self.view == view;
                div()
                    .id(label)
                    .mx_2()
                    .mb_1()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .flex()
                    .justify_between()
                    .cursor_pointer()
                    .bg(if selected { rgb(theme.raised) } else { rgb(theme.rail) })
                    .hover(|style| style.bg(rgb(theme.surface)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.view = view;
                        cx.notify();
                    }))
                    .child(div().text_sm().child(label))
                    .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.faint)).child(count.to_string()))
            }))
            .child(div().px_3().pt_3().pb_1().text_xs().text_color(rgb(theme.faint)).child("LIBRARY"))
            .child(
                div()
                    .id("templates")
                    .flex_1()
                    .overflow_y_scroll()
                    .px_2()
                    .children(self.templates.iter().filter(|template| {
                        filter.is_empty()
                            || template.name.to_ascii_lowercase().contains(filter)
                            || template.title.to_ascii_lowercase().contains(filter)
                    }).map(|template| {
                        let id = template.id;
                        let selected = self.view == View::Template(id);
                        div()
                            .id(SharedString::from(id.to_string()))
                            .mb_1()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .cursor_pointer()
                            .bg(if selected { rgb(theme.raised) } else { rgb(theme.rail) })
                            .border_1()
                            .border_color(if selected { rgb(theme.accent) } else { rgb(theme.rail) })
                            .hover(|style| style.bg(rgb(theme.surface)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pull_fields(cx);
                                this.view = View::Template(id);
                                this.fields.bound = None;
                                cx.notify();
                            }))
                            .child(div().text_sm().child(template.name.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(theme.faint))
                                    .child(if template.traits().is_empty() { template.title.clone() } else { template.traits().join("  ") }),
                            )
                    })),
            )
            .child(
                div()
                    .p_2()
                    .border_t_1()
                    .border_color(rgb(theme.line))
                    .flex()
                    .gap_2()
                    .child(
                        chip(theme, "New")
                            .id("new-template")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pull_fields(cx);
                                let mut template = Template::default();
                                template.name = unique_name(&this.templates, "New Template");
                                let id = template.id;
                                this.templates.push(template);
                                this.view = View::Template(id);
                                this.fields.bound = None;
                                this.persist();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(theme.surface))
                            .child(self.fields.filter.clone()),
                    ),
            )
    }

    fn stage(&mut self, theme: Theme, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("stage")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .p_5()
            .child(match self.view {
                View::Template(_) => self.editor(theme, cx).into_any_element(),
                View::Activity => self.activity(theme, cx).into_any_element(),
                View::Center => self.center_view(theme, cx).into_any_element(),
                View::Scheduled => self.scheduled(theme, cx).into_any_element(),
                View::Diagnostics => self.diagnostics_view(theme, cx).into_any_element(),
            })
    }

    fn editor(&mut self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(template) = self.current().cloned() else {
            return div().child("Template missing").into_any_element();
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.banner_stage(theme, &template, cx))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(self.card(theme, "Content", div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(labeled(theme, "Name", self.fields.name.clone()))
                        .child(labeled(theme, "Title", self.fields.title.clone()))
                        .child(labeled(theme, "Subtitle", self.fields.subtitle.clone()))
                        .child(labeled(theme, "Message", self.fields.message.clone()))
                        .when(template.title_issue().is_some(), |this| {
                            this.child(div().text_xs().text_color(rgb(theme.warn)).child(template.title_issue().unwrap_or("")))
                        })))
                    .child(self.card(theme, "Delivery", div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(choice_row(theme, "Sound", sound_label(&template.sound), cx, |this, cx| {
                            cycle_sound(this);
                            cx.notify();
                        }))
                        .child(choice_row(theme, "Level", template.level.label().to_string(), cx, |this, cx| {
                            if let Some(template) = this.current_mut() {
                                template.level = next_level(template.level);
                            }
                            cx.notify();
                        }))
                        .child(labeled(theme, "Group", self.fields.group.clone()))
                        .child(labeled(theme, "Thread", self.fields.thread.clone()))
                        .child(choice_row(theme, "Delay", if template.delay == 0.0 { "immediate".into() } else { format!("{}s", template.delay as i32) }, cx, |this, cx| {
                            if let Some(template) = this.current_mut() {
                                template.delay = if template.delay >= 60.0 { 0.0 } else { template.delay + 5.0 };
                            }
                            cx.notify();
                        }))
                        .child(choice_row(theme, "Repeat", format!("×{}", template.repeat_count), cx, |this, cx| {
                            if let Some(template) = this.current_mut() {
                                template.repeat_count = if template.repeat_count >= 20 { 1 } else { template.repeat_count + 1 };
                            }
                            cx.notify();
                        }))
                        .child(choice_row(theme, "Badge", if template.badge_enabled { template.badge.to_string() } else { "Off".into() }, cx, |this, cx| {
                            if let Some(template) = this.current_mut() {
                                template.badge_enabled = !template.badge_enabled;
                            }
                            cx.notify();
                        })))),
            )
            .child(self.card(theme, "Interaction", div()
                .flex()
                .flex_col()
                .gap_2()
                .child(choice_row(theme, "On click", template.click_action.label().to_string(), cx, |this, cx| {
                    if let Some(template) = this.current_mut() {
                        template.click_action = next_click(template.click_action);
                    }
                    cx.notify();
                }))
                .when(template.click_action == ClickAction::OpenUrl, |this| this.child(labeled(theme, "URL", self.fields.url.clone())))
                .when(template.click_action == ClickAction::ActivateApp, |this| this.child(labeled(theme, "Bundle", self.fields.bundle.clone())))
                .when(template.click_action == ClickAction::RunCommand, |this| this.child(labeled(theme, "Command", self.fields.command.clone())))
                .child(choice_row(theme, "Buttons", if template.actions_enabled { format!("{} actions", template.actions.len()) } else { "Off".into() }, cx, |this, cx| {
                    if let Some(template) = this.current_mut() {
                        template.actions_enabled = !template.actions_enabled;
                    }
                    cx.notify();
                }))
                .when(template.actions_enabled, |this| {
                    this.children(template.actions.iter().map(|action| {
                        div().text_sm().text_color(rgb(theme.muted)).child(format!(
                            "{}{}{}",
                            action.title,
                            if action.symbol.is_empty() { String::new() } else { format!("  @{}", action.symbol) },
                            if action.destructive { "  destructive" } else { "" }
                        ))
                    }))
                    .child(
                        chip(theme, "Add button")
                            .id("add-action")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(template) = this.current_mut() {
                                    if template.actions.len() < ActionButton::MAX {
                                        let title = format!("Button {}", template.actions.len() + 1);
                                        template.actions.push(ActionButton::new(title));
                                    }
                                }
                                cx.notify();
                            })),
                    )
                })
                .child(choice_row(theme, "Reply", if template.reply_enabled { "On".into() } else { "Off".into() }, cx, |this, cx| {
                    if let Some(template) = this.current_mut() {
                        template.reply_enabled = !template.reply_enabled;
                    }
                    cx.notify();
                }))
                .when(template.reply_enabled, |this| {
                    this.child(labeled(theme, "Button", self.fields.reply_button.clone()))
                        .child(labeled(theme, "Placeholder", self.fields.reply_placeholder.clone()))
                })
                .child(choice_row(theme, "Dismiss", if template.report_dismiss { "Report".into() } else { "Ignore".into() }, cx, |this, cx| {
                    if let Some(template) = this.current_mut() {
                        template.report_dismiss = !template.report_dismiss;
                    }
                    cx.notify();
                }))
                .child(labeled(theme, "Image", self.fields.image.clone()))
                .child(
                    div().flex().gap_2()
                        .child(chip(theme, "Preview sound").id("preview-sound").on_click(cx.listener(|this, _, _, cx| {
                            this.pull_fields(cx);
                            if let Some(template) = this.current() {
                                preview_sound(&template.sound);
                            }
                            cx.notify();
                        })))
                        .child(chip(theme, "Duplicate").id("dup").on_click(cx.listener(|this, _, _, cx| {
                            this.pull_fields(cx);
                            if let Some(template) = this.current().cloned() {
                                let mut copy = template;
                                copy.id = Uuid::new_v4();
                                copy.name = unique_name(&this.templates, &format!("{} copy", copy.name));
                                let id = copy.id;
                                this.templates.push(copy);
                                this.view = View::Template(id);
                                this.fields.bound = None;
                                this.persist();
                            }
                            cx.notify();
                        })))
                        .child(chip(theme, "Delete").id("delete").on_click(cx.listener(|this, _, _, cx| {
                            if let View::Template(id) = this.view {
                                this.templates.retain(|template| template.id != id);
                                this.view = this.templates.first().map(|template| View::Template(template.id)).unwrap_or(View::Activity);
                                this.fields.bound = None;
                                this.persist();
                            }
                            cx.notify();
                        }))),
                )))
            .when(self.show_history, |this| this.child(self.history(theme, template.id, cx)))
            .into_any_element()
    }

    fn banner_stage(&self, theme: Theme, template: &Template, cx: &mut Context<Self>) -> impl IntoElement {
        let actions: Vec<_> = if template.actions_enabled {
            template.actions.iter().filter(|action| !action.title.trim().is_empty()).take(4).collect()
        } else {
            Vec::new()
        };
        div()
            .id("banner-stage")
            .rounded_2xl()
            .p_6()
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.line))
            .flex()
            .flex_col()
            .gap_3()
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.banner_hover = *hovered;
                cx.notify();
            }))
            .child(div().text_xs().text_color(rgb(theme.faint)).child("LIVE PREVIEW"))
            .child(
                div()
                    .w(px(380.))
                    .rounded_2xl()
                    .p_4()
                    .bg(rgb(theme.raised))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .shadow_lg()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .w(px(36.))
                            .h(px(36.))
                            .rounded_lg()
                            .bg(rgb(theme.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(theme.accent_ink))
                            .child("N"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(if template.title.is_empty() { APP_NAME.to_string() } else { template.title.clone() }))
                            .when(!template.subtitle.is_empty(), |this| {
                                this.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(template.subtitle.clone()))
                            })
                            .child(div().text_sm().text_color(rgb(theme.muted)).child(template.message.clone())),
                    )
                    .when(self.banner_hover && (!actions.is_empty() || template.reply_enabled), |this| {
                        this.child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded_full()
                                .bg(rgb(theme.surface))
                                .text_sm()
                                .child(if actions.len() == 1 && !template.reply_enabled {
                                    actions[0].title.clone()
                                } else if actions.is_empty() {
                                    template.reply_button_title.clone()
                                } else {
                                    "Options".into()
                                }),
                        )
                    }),
            )
            .child(div().text_xs().text_color(rgb(theme.faint)).child("Hover the banner to reveal actions. The preview follows the template as you edit."))
    }

    fn history(&self, theme: Theme, template_id: Uuid, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.history_filter;
        let rows: Vec<_> = self.service.events.iter().filter(|event| {
            event.template_id == Some(template_id) && match filter {
                HistoryFilter::All => true,
                HistoryFilter::Interactions => event.kind.is_interaction(),
                HistoryFilter::Errors => event.kind == EventKind::Error,
            }
        }).take(12).cloned().collect();
        self.card(theme, "History", div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div().flex().gap_2()
                    .child(chip(theme, "All").id("hist-all").on_click(cx.listener(|this, _, _, cx| { this.history_filter = HistoryFilter::All; cx.notify(); })))
                    .child(chip(theme, "Interactions").id("hist-int").on_click(cx.listener(|this, _, _, cx| { this.history_filter = HistoryFilter::Interactions; cx.notify(); })))
                    .child(chip(theme, "Errors").id("hist-err").on_click(cx.listener(|this, _, _, cx| { this.history_filter = HistoryFilter::Errors; cx.notify(); })))
                    .child(chip(theme, "Clear").id("hist-clear").on_click(cx.listener(move |this, _, _, cx| { this.service.clear_log(Some(template_id)); cx.notify(); }))),
            )
            .when(rows.is_empty(), |this| this.child(div().text_sm().text_color(rgb(theme.faint)).child("Send to start the history.")))
            .children(rows.into_iter().map(|event| event_line(theme, event))))
    }

    fn activity(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.service.events.clone();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading(theme, "Activity", &format!("{} events", rows.len())))
            .child(chip(theme, "Clear log").id("clear-log").on_click(cx.listener(|this, _, _, cx| {
                this.service.clear_log(None);
                cx.notify();
            })))
            .when(rows.is_empty(), |this| this.child(empty(theme, "No activity yet", "Pick a template and send it. Deliveries, clicks, and replies land here.")))
            .children(rows.into_iter().map(|event| {
                let id = event.id;
                div()
                    .id(SharedString::from(id.to_string()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_event = Some(id);
                        cx.notify();
                    }))
                    .child(event_line(theme, event))
            }))
    }

    fn center_view(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading(theme, "Notification Center", &format!("{} delivered", self.service.delivered.len())))
            .child(
                div().flex().gap_2()
                    .child(chip(theme, "Clear badge").id("clear-badge").on_click(cx.listener(|this, _, _, cx| { this.service.set_badge(0); cx.notify(); })))
                    .child(chip(theme, "Remove all").id("remove-all").on_click(cx.listener(|this, _, _, cx| {
                        let ids: Vec<_> = this.service.delivered.iter().map(|item| item.id.clone()).collect();
                        for id in &ids { cx.dismiss_system_notification(id).detach(); }
                        this.service.remove_all_delivered();
                        cx.notify();
                    }))),
            )
            .when(self.service.delivered.is_empty(), |this| this.child(empty(theme, "Nothing delivered", "Sent notifications stay here until you remove them.")))
            .children(self.service.delivered.iter().map(|item| {
                let id = item.id.clone();
                div()
                    .p_3()
                    .mb_2()
                    .rounded_xl()
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .child(div().text_sm().child(item.title.clone()))
                    .child(div().text_xs().text_color(rgb(theme.muted)).child(item.body.clone()))
                    .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.faint)).child(item.id.clone()))
                    .child(chip(theme, "Remove").id(SharedString::from(format!("rm-{id}"))).on_click(cx.listener(move |this, _, _, cx| {
                        cx.dismiss_system_notification(&id).detach();
                        this.service.remove(&[id.clone()]);
                        cx.notify();
                    })))
            }))
    }

    fn scheduled(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading(theme, "Scheduled", &format!("{} pending", self.service.pending.len())))
            .child(chip(theme, "Cancel all").id("cancel-all").on_click(cx.listener(|this, _, _, cx| { this.service.cancel_all(); cx.notify(); })))
            .when(self.service.pending.is_empty(), |this| this.child(empty(theme, "Nothing scheduled", "Give a template a delay. It counts down here until delivery.")))
            .children(self.service.pending.iter().map(|item| {
                let remaining = (item.fire_at - Local::now()).num_milliseconds().max(0) as f64 / 1000.0;
                let id = item.id.clone();
                div()
                    .p_3()
                    .mb_2()
                    .rounded_xl()
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .flex()
                    .justify_between()
                    .child(div().child(div().text_sm().child(item.title.clone())).child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.warn)).child(format!("{remaining:.1}s"))))
                    .child(chip(theme, "Cancel").id(SharedString::from(format!("cx-{id}"))).on_click(cx.listener(move |this, _, _, cx| {
                        this.service.cancel(&[id.clone()]);
                        cx.notify();
                    })))
            }))
    }

    fn diagnostics_view(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading(theme, "Health", &format!("{} issues", self.diagnostics.issue_count())))
            .child(
                div().flex().gap_2()
                    .child(chip(theme, "Re-run").id("rerun").on_click(cx.listener(|this, _, _, cx| {
                        let current = this.current().cloned();
                        this.diagnostics.run(&this.service, current.as_ref());
                        cx.notify();
                    })))
                    .child(chip(theme, "Send test banner").id("test").on_click(cx.listener(|this, _, _, cx| this.send_test(cx)))),
            )
            .when(self.test_waiting, |this| {
                this.child(self.card(theme, "Did a banner appear?", div()
                    .flex()
                    .gap_2()
                    .child(chip(theme, "Yes").id("saw").on_click(cx.listener(|this, _, _, cx| { this.test_waiting = false; this.status = "Banners are working.".into(); cx.notify(); })))
                    .child(chip(theme, "No").id("missed").on_click(cx.listener(|this, _, _, cx| { this.test_waiting = false; this.guide = Some(0); cx.notify(); })))))
            })
            .when(self.guide.is_some(), |this| {
                let step = self.guide.unwrap_or(0);
                let checks: Vec<_> = self.diagnostics.checks.iter().filter(|check| check.affects_banners).cloned().collect();
                this.child(if let Some(check) = checks.get(step) {
                    self.card(theme, &format!("Step {} of {}", step + 1, checks.len()), div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_sm().child(check.title.clone()))
                        .child(div().text_sm().text_color(rgb(theme.muted)).child(check.summary.clone()))
                        .child(div().flex().gap_2()
                            .child(chip(theme, "Next cause").id("next-cause").on_click(cx.listener(|this, _, _, cx| {
                                this.guide = Some(this.guide.unwrap_or(0) + 1);
                                cx.notify();
                            })))
                            .child(chip(theme, "Done").id("guide-done").on_click(cx.listener(|this, _, _, cx| { this.guide = None; cx.notify(); })))))
                    .into_any_element()
                } else {
                    div().text_sm().child("Out of known causes.").into_any_element()
                })
            })
            .children(self.diagnostics.checks.iter().map(|check| {
                let id = check.id.clone();
                let open = self.expanded.as_deref() == Some(check.id.as_str());
                let color = match check.status {
                    CheckStatus::Problem => theme.danger,
                    CheckStatus::Warning => theme.warn,
                    CheckStatus::Ok => theme.ok,
                    _ => theme.muted,
                };
                div()
                    .id(SharedString::from(check.id.clone()))
                    .p_3()
                    .rounded_xl()
                    .bg(rgb(theme.surface))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.expanded = if this.expanded.as_deref() == Some(id.as_str()) { None } else { Some(id.clone()) };
                        cx.notify();
                    }))
                    .child(div().flex().justify_between().child(div().text_sm().child(check.title.clone())).child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(color)).child(check.status.label())))
                    .child(div().text_xs().text_color(rgb(theme.muted)).child(check.summary.clone()))
                    .when(open, |this| {
                        this.child(div().mt_2().text_xs().text_color(rgb(theme.faint)).child(check.why.clone()))
                            .children(check.steps.iter().enumerate().map(|(index, step)| {
                                div().text_xs().child(format!("{}. {step}", index + 1))
                            }))
                    })
            }))
    }

    fn inspector(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if let Some(template) = self.current() {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(section_label(theme, "REQUEST"))
                .child(meta(theme, "identifier", if template.group_id.is_empty() { "uuid" } else { &template.group_id }))
                .child(meta(theme, "level", template.level.raw()))
                .child(meta(theme, "sound", &template.sound_file()))
                .child(meta(theme, "trigger", &if template.delay > 0.0 { format!("{}s", template.delay as i32) } else { "immediate".into() }))
                .child(section_label(theme, "SWIFT"))
                .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.muted)).child(template.swift_snippet()))
                .child(section_label(theme, "USERINFO"))
                .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.muted)).child(template.user_info_json()))
                .into_any_element()
        } else if let Some(id) = self.selected_event {
            if let Some(event) = self.service.events.iter().find(|event| event.id == id) {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(meta(theme, "kind", event.kind.raw()))
                    .child(meta(theme, "time", &event.time_label()))
                    .child(div().text_sm().child(event.title.clone()))
                    .child(div().font_family("JetBrains Mono").text_xs().child(event.detail.clone()))
                    .into_any_element()
            } else {
                div().text_sm().text_color(rgb(theme.faint)).child("Select an event.").into_any_element()
            }
        } else {
            div().text_sm().text_color(rgb(theme.faint)).child("Select a template or an event.").into_any_element()
        };
        div()
            .id("inspector")
            .w(px(360.))
            .h_full()
            .overflow_y_scroll()
            .p_4()
            .bg(rgb(theme.rail))
            .border_l_1()
            .border_color(rgb(theme.line))
            .child(section_label(theme, "INSPECTOR"))
            .child(body)
            .child(section_label(theme, "ENVIRONMENT"))
            .child(meta(theme, "platform", std::env::consts::OS))
            .child(meta(theme, "badge", &self.service.badge.to_string()))
            .child(meta(theme, "delivered", &self.service.delivered.len().to_string()))
            .child(
                chip(theme, "Copy snippet")
                    .id("copy-snippet")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pull_fields(cx);
                        if let Some(template) = this.current() {
                            cx.write_to_clipboard(ClipboardItem::new_string(template.swift_snippet()));
                            this.service.log(EventKind::Info, "Copied Swift snippet", template.name.clone());
                        }
                        cx.notify();
                    })),
            )
    }

    fn status_bar(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let blockers = self.diagnostics.blockers().len();
        div()
            .h(px(28.))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .border_t_1()
            .border_color(rgb(theme.line))
            .bg(rgb(theme.rail))
            .text_xs()
            .text_color(rgb(theme.muted))
            .child(self.status.clone())
            .child(div().flex_1())
            .when(blockers > 0, |this| {
                this.child(
                    div()
                        .id("blocker")
                        .text_color(rgb(theme.warn))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| { this.view = View::Diagnostics; cx.notify(); }))
                        .child(format!("{blockers} banner blocker(s)")),
                )
            })
            .child(format!("{} in center", self.service.delivered.len()))
            .child(if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl+K" })
    }

    fn palette(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.fields.palette.read(cx).text();
        let commands = palette_commands(self, &query);
        div()
            .id("palette-scrim")
            .absolute()
            .inset_0()
            .bg(gpui::rgba(0x00000088))
            .flex()
            .justify_center()
            .pt(px(80.))
            .on_click(cx.listener(|this, _, _, cx| { this.show_palette = false; cx.notify(); }))
            .child(
                div()
                    .id("palette")
                    .w(px(560.))
                    .rounded_2xl()
                    .bg(rgb(theme.raised))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .shadow_lg()
                    .p_3()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(self.fields.palette.clone())
                    .children(commands.into_iter().enumerate().map(|(index, command)| {
                        let selected = index == self.palette_index;
                        let action = command.action;
                        div()
                            .id(("cmd", index))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if selected { rgb(theme.surface) } else { rgb(theme.raised) })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_palette = false;
                                run_palette(this, action, cx);
                            }))
                            .child(div().text_sm().child(command.title))
                    })),
            )
    }

    fn settings(&self, theme: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("settings-scrim")
            .absolute()
            .inset_0()
            .bg(gpui::rgba(0x00000066))
            .flex()
            .justify_center()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| { this.show_settings = false; cx.notify(); }))
            .child(
                div()
                    .id("settings-panel")
                    .w(px(480.))
                    .rounded_2xl()
                    .bg(rgb(theme.raised))
                    .border_1()
                    .border_color(rgb(theme.line))
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(div().text_lg().child("Settings"))
                    .child(div().text_sm().text_color(rgb(theme.muted)).child("Appearance, the command-line tool, and the template library."))
                    .child(chip(theme, "Toggle appearance").id("set-appearance").on_click(cx.listener(|this, _, _, cx| {
                        this.prefs.appearance = if this.prefs.appearance == Appearance::Dark { Appearance::Light } else { Appearance::Dark };
                        this.persist();
                        cx.notify();
                    })))
                    .child(chip(theme, "Show install banner").id("set-banner").on_click(cx.listener(|this, _, _, cx| {
                        this.prefs.cli_banner_dismissed = false;
                        this.persist();
                        cx.notify();
                    })))
                    .child(chip(theme, "Add default templates").id("set-defaults").on_click(cx.listener(|this, _, _, cx| {
                        for mut template in Template::defaults() {
                            template.id = Uuid::new_v4();
                            template.name = unique_name(&this.templates, &template.name);
                            this.templates.push(template);
                        }
                        this.persist();
                        cx.notify();
                    })))
                    .child(chip(theme, "Reset ignored checks").id("set-reset").on_click(cx.listener(|this, _, _, cx| {
                        this.prefs.acknowledged.clear();
                        this.diagnostics.acknowledged.clear();
                        this.persist();
                        cx.notify();
                    })))
                    .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.faint)).child(notification_lab::paths::templates_path().display().to_string()))
                    .child(chip(theme, "Close").id("set-close").on_click(cx.listener(|this, _, _, cx| { this.show_settings = false; cx.notify(); }))),
            )
    }

    fn card(&self, theme: Theme, title: &str, body: impl IntoElement) -> impl IntoElement {
        div()
            .flex_1()
            .rounded_2xl()
            .p_4()
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.line))
            .child(div().text_xs().text_color(rgb(theme.faint)).mb_2().child(title.to_string()))
            .child(body)
    }
}

fn chip(theme: Theme, label: &str) -> gpui::Div {
    div()
        .px_3()
        .py_1()
        .rounded_full()
        .bg(rgb(theme.raised))
        .border_1()
        .border_color(rgb(theme.line))
        .text_xs()
        .cursor_pointer()
        .hover(|style| style.border_color(rgb(theme.accent)))
        .child(label.to_string())
}

fn labeled(theme: Theme, label: &str, field: Entity<TextField>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().text_color(rgb(theme.faint)).child(label.to_string()))
        .child(div().px_2().py_1().rounded_md().bg(rgb(theme.raised)).border_1().border_color(rgb(theme.line)).child(field))
}

fn choice_row(theme: Theme, label: &str, value: String, cx: &mut Context<Lab>, on_click: impl Fn(&mut Lab, &mut Context<Lab>) + 'static) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("choice-{label}")))
        .flex()
        .justify_between()
        .items_center()
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
        .child(div().text_xs().text_color(rgb(theme.faint)).child(label.to_string()))
        .child(div().text_sm().child(value))
}

fn heading(theme: Theme, title: &str, detail: &str) -> impl IntoElement {
    div()
        .child(div().text_2xl().font_weight(gpui::FontWeight::SEMIBOLD).child(title.to_string()))
        .child(div().text_sm().text_color(rgb(theme.muted)).child(detail.to_string()))
}

fn empty(theme: Theme, title: &str, message: &str) -> impl IntoElement {
    div()
        .p_6()
        .child(div().text_sm().child(title.to_string()))
        .child(div().text_xs().text_color(rgb(theme.faint)).child(message.to_string()))
}

fn event_line(theme: Theme, event: notification_lab::model::LogEvent) -> impl IntoElement {
    div()
        .flex()
        .gap_3()
        .py_1()
        .child(div().font_family("JetBrains Mono").text_xs().text_color(rgb(theme.faint)).child(event.time_label()))
        .child(div().text_xs().text_color(rgb(theme.accent)).child(event.kind.raw()))
        .child(div().text_sm().child(event.title.clone()))
}

fn meta(theme: Theme, key: &str, value: &str) -> impl IntoElement {
    div()
        .flex()
        .gap_2()
        .child(div().w(px(84.)).font_family("JetBrains Mono").text_xs().text_color(rgb(theme.faint)).child(key.to_string()))
        .child(div().font_family("JetBrains Mono").text_xs().child(if value.is_empty() { "—".to_string() } else { value.to_string() }))
}

fn section_label(theme: Theme, label: &str) -> impl IntoElement {
    div().mt_3().text_xs().text_color(rgb(theme.faint)).child(label.to_string())
}

fn sound_label(sound: &str) -> String {
    if sound == SoundChoice::NONE { "None".into() } else if sound == SoundChoice::DEFAULT { "Default".into() } else { sound.into() }
}

fn cycle_sound(lab: &mut Lab) {
    let mut names = vec![SoundChoice::NONE.to_string(), SoundChoice::DEFAULT.to_string()];
    names.extend(SoundChoice::system());
    if let Some(template) = lab.current_mut() {
        let index = names.iter().position(|name| name == &template.sound).unwrap_or(0);
        template.sound = names[(index + 1) % names.len()].clone();
    }
}

fn next_level(level: Level) -> Level {
    match level {
        Level::Passive => Level::Active,
        Level::Active => Level::TimeSensitive,
        Level::TimeSensitive => Level::Critical,
        Level::Critical => Level::Passive,
    }
}

fn next_click(action: ClickAction) -> ClickAction {
    match action {
        ClickAction::None => ClickAction::OpenUrl,
        ClickAction::OpenUrl => ClickAction::ActivateApp,
        ClickAction::ActivateApp => ClickAction::RunCommand,
        ClickAction::RunCommand => ClickAction::None,
    }
}

fn unique_name(templates: &[Template], base: &str) -> String {
    if !templates.iter().any(|template| template.name == base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let name = format!("{base} {n}");
        if !templates.iter().any(|template| template.name == name) {
            return name;
        }
        n += 1;
    }
}

struct PaletteCommand {
    title: String,
    action: PaletteAction,
}

#[derive(Clone, Copy)]
enum PaletteAction {
    Send,
    New,
    Activity,
    Center,
    Scheduled,
    Diagnostics,
    Settings,
    Template(Uuid),
}

fn palette_commands(lab: &Lab, query: &str) -> Vec<PaletteCommand> {
    let mut commands = vec![
        PaletteCommand { title: "Send current template".into(), action: PaletteAction::Send },
        PaletteCommand { title: "New template".into(), action: PaletteAction::New },
        PaletteCommand { title: "Activity".into(), action: PaletteAction::Activity },
        PaletteCommand { title: "Notification Center".into(), action: PaletteAction::Center },
        PaletteCommand { title: "Scheduled".into(), action: PaletteAction::Scheduled },
        PaletteCommand { title: "Diagnostics".into(), action: PaletteAction::Diagnostics },
        PaletteCommand { title: "Settings".into(), action: PaletteAction::Settings },
    ];
    for template in &lab.templates {
        commands.push(PaletteCommand { title: template.name.clone(), action: PaletteAction::Template(template.id) });
    }
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        commands
    } else {
        commands.into_iter().filter(|command| command.title.to_ascii_lowercase().contains(&needle)).collect()
    }
}

fn run_palette(lab: &mut Lab, action: PaletteAction, cx: &mut Context<Lab>) {
    match action {
        PaletteAction::Send => lab.send_current(cx),
        PaletteAction::New => {
            let mut template = Template::default();
            template.name = unique_name(&lab.templates, "New Template");
            let id = template.id;
            lab.templates.push(template);
            lab.view = View::Template(id);
            lab.fields.bound = None;
        }
        PaletteAction::Activity => lab.view = View::Activity,
        PaletteAction::Center => lab.view = View::Center,
        PaletteAction::Scheduled => lab.view = View::Scheduled,
        PaletteAction::Diagnostics => lab.view = View::Diagnostics,
        PaletteAction::Settings => lab.show_settings = true,
        PaletteAction::Template(id) => {
            lab.view = View::Template(id);
            lab.fields.bound = None;
        }
    }
    cx.notify();
}

fn install_cli() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let helper = exe.with_file_name("notiflab");
    if !helper.exists() {
        return Err("Build the workspace so notiflab sits next to the app.".into());
    }
    let dir = dirs::home_dir().ok_or("No home directory")?.join(".local/bin");
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let link = dir.join("notiflab");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&helper, &link).map_err(|err| err.to_string())?;
    Ok(link.display().to_string())
}

fn start_cli_server(tx: Sender<Incoming>) {
    let path = notification_lab::paths::socket_path();
    let _ = std::fs::remove_file(&path);
    std::thread::spawn(move || {
        let Ok(listener) = UnixListener::bind(&path) else { return };
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || handle_client(stream, tx));
        }
    });
}

fn handle_client(stream: UnixStream, tx: Sender<Incoming>) {
    let mut writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(_) => return,
    };
    let reader = BufReader::new(stream);
    for line in reader.lines().map_while(Result::ok) {
        let Ok(request) = serde_json::from_str::<Request>(&line) else { continue };
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx.send(Incoming { request, reply: reply_tx }).is_err() {
            break;
        }
        if let Ok(response) = reply_rx.recv_timeout(Duration::from_secs(20)) {
            let _ = writeln!(writer, "{}", serde_json::to_string(&response).unwrap_or_default());
        }
    }
}

fn bind_keys(cx: &mut App) {
    let send = if cfg!(target_os = "macos") { "cmd-enter" } else { "ctrl-enter" };
    let palette = if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-k" };
    let new = if cfg!(target_os = "macos") { "cmd-n" } else { "ctrl-n" };
    let dup = if cfg!(target_os = "macos") { "cmd-d" } else { "ctrl-d" };
    let inspector = if cfg!(target_os = "macos") { "cmd-alt-i" } else { "ctrl-alt-i" };
    let history = if cfg!(target_os = "macos") { "cmd-shift-y" } else { "ctrl-shift-y" };
    let snippet = if cfg!(target_os = "macos") { "cmd-shift-c" } else { "ctrl-shift-c" };
    let settings = if cfg!(target_os = "macos") { "cmd-," } else { "ctrl-," };
    cx.bind_keys([
        KeyBinding::new(send, SendCurrent, None),
        KeyBinding::new(palette, OpenPalette, None),
        KeyBinding::new("escape", ClosePalette, None),
        KeyBinding::new(new, NewTemplate, None),
        KeyBinding::new(dup, DuplicateTemplate, None),
        KeyBinding::new(inspector, ToggleInspector, None),
        KeyBinding::new(history, ToggleHistory, None),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-1" } else { "ctrl-1" }, ShowActivity, None),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-2" } else { "ctrl-2" }, ShowCenter, None),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-3" } else { "ctrl-3" }, ShowScheduled, None),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-4" } else { "ctrl-4" }, ShowDiagnostics, None),
        KeyBinding::new(if cfg!(target_os = "macos") { "cmd-r" } else { "ctrl-r" }, RunDiagnostics, None),
        KeyBinding::new(snippet, CopySnippet, None),
        KeyBinding::new(settings, OpenSettings, None),
    ]);
}

fn main() {
    let (tx, rx) = mpsc::channel();
    start_cli_server(tx);
    let screenshot = std::env::var("NOTIFLAB_SNAPSHOT").is_ok() || std::env::var("NOTIFLAB_SCENE").is_ok();
    application().with_quit_mode(QuitMode::LastWindowClosed).run(move |cx: &mut App| {
        cx.set_app_identity(APP_ID, APP_NAME);
        text_field::bind_text_keys(cx);
        bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1360.), px(860.)), cx);
        let rx = std::sync::Mutex::new(Some(rx));
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            {
                let rx = rx.lock().unwrap().take().unwrap();
                move |window, cx| {
                    let view = cx.new(|cx| Lab::new(window, cx, rx, screenshot));
                    let timer = view.clone();
                    window.spawn(cx, async move |cx| {
                        loop {
                            cx.background_executor().timer(Duration::from_millis(250)).await;
                            let _ = timer.update(cx, |lab, cx| lab.tick(cx));
                        }
                    }).detach();
                    view
                }
            },
        )
        .detach_and_log_err(cx);

        cx.on_action(|_: &QuitApp, cx| cx.quit());
        cx.activate(true);
    });
}

// Silence unused import warnings until click handling is wired through the service.
#[allow(dead_code)]
fn _keep() {
    let _ = open_target;
    let _ = ClearLog;
    let _ = RemoveAll;
}
