//! notiflab — command-line client for Notification Lab.
//! Talks to the running workbench over a local socket and starts it when needed.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::time::Duration;

use notification_lab::cli::{parse_duration, Request};
use notification_lab::VERSION;
use serde_json::{json, Value};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json_out = args.iter().any(|arg| arg == "--json");
    args.retain(|arg| arg != "--json");
    let command = args.first().cloned().unwrap_or_else(|| "help".into());
    let rest = args.into_iter().skip(1).collect::<Vec<_>>();
    let code = match command.as_str() {
        "help" | "--help" | "-h" => {
            print_help(rest.first().map(String::as_str));
            0
        }
        "version" | "--version" | "-v" => {
            println!("notiflab {VERSION}");
            0
        }
        "send" => cmd_send(&rest, json_out),
        "snippet" => cmd_snippet(&rest, json_out),
        "templates" | "template" => cmd_templates(&rest, json_out),
        "list" | "ls" | "delivered" => cmd_list(json_out),
        "pending" | "scheduled" => cmd_pending(json_out),
        "log" | "logs" => cmd_log(&rest, json_out),
        "status" => cmd_status(json_out),
        "diagnose" | "doctor" => cmd_diagnose(json_out),
        "remove" | "rm" => cmd_ids("remove", &rest),
        "cancel" => cmd_ids("cancel", &rest),
        "badge" => cmd_badge(&rest),
        "test" => cmd_simple("test"),
        "restart-nc" => cmd_simple("restart-nc"),
        "open" => cmd_open(&rest),
        other => {
            eprintln!("Unknown command “{other}”.");
            print_help(None);
            1
        }
    };
    std::process::exit(code);
}

fn cmd_send(args: &[String], json_out: bool) -> i32 {
    let options = match parse_send(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    match call("send", options) {
        Ok(payload) => {
            if let Some(error) = payload.get("error").and_then(Value::as_str) {
                eprintln!("error: {error}");
                return 1;
            }
            if json_out {
                println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
            } else if let Some(ids) = payload.get("ids").and_then(Value::as_array) {
                for id in ids {
                    eprintln!("sent {}", id.as_str().unwrap_or(""));
                }
            }
            0
        }
        Err(error) => {
            eprintln!("error: {error}");
            2
        }
    }
}

fn cmd_snippet(args: &[String], json_out: bool) -> i32 {
    let options = match parse_send(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    match call("snippet", options) {
        Ok(payload) => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
            } else {
                println!("{}", payload.get("snippet").and_then(Value::as_str).unwrap_or(""));
            }
            0
        }
        Err(error) => {
            eprintln!("error: {error}");
            2
        }
    }
}

fn cmd_templates(args: &[String], json_out: bool) -> i32 {
    if let Some(name) = args.first() {
        return match call("template", json!({"name": name})) {
            Ok(payload) => {
                println!("{}", serde_json::to_string_pretty(payload.get("template").unwrap_or(&payload)).unwrap_or_default());
                0
            }
            Err(error) => {
                eprintln!("error: {error}");
                2
            }
        };
    }
    match call("templates", json!({})) {
        Ok(payload) => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&payload["templates"]).unwrap_or_default());
            } else if let Some(list) = payload["templates"].as_array() {
                for template in list {
                    println!(
                        "{:<22} {}",
                        template["name"].as_str().unwrap_or(""),
                        template["title"].as_str().unwrap_or("")
                    );
                }
            }
            0
        }
        Err(error) => {
            eprintln!("error: {error}");
            2
        }
    }
}

fn cmd_list(json_out: bool) -> i32 {
    print_payload("delivered", json!({}), json_out)
}

fn cmd_pending(json_out: bool) -> i32 {
    print_payload("pending", json!({}), json_out)
}

fn cmd_log(args: &[String], json_out: bool) -> i32 {
    let mut limit = 30;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "-n" || arg == "--limit" {
            limit = iter.next().and_then(|value| value.parse().ok()).unwrap_or(limit);
        }
    }
    print_payload("log", json!({"limit": limit}), json_out)
}

fn cmd_status(json_out: bool) -> i32 {
    print_payload("status", json!({}), json_out)
}

fn cmd_diagnose(json_out: bool) -> i32 {
    match call("diagnose", json!({})) {
        Ok(payload) => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
            } else if let Some(checks) = payload["checks"].as_array() {
                for check in checks {
                    println!(
                        "{:<12} {:<28} {}",
                        check["status"].as_str().unwrap_or(""),
                        check["title"].as_str().unwrap_or(""),
                        check["summary"].as_str().unwrap_or("")
                    );
                }
            }
            let blockers = payload["blockers"].as_array().map(|items| items.len()).unwrap_or(0);
            if blockers > 0 { 3 } else { 0 }
        }
        Err(error) => {
            eprintln!("error: {error}");
            2
        }
    }
}

fn cmd_ids(command: &str, args: &[String]) -> i32 {
    let all = args.iter().any(|arg| arg == "--all" || arg == "-a");
    let ids: Vec<_> = args.iter().filter(|arg| !arg.starts_with('-')).cloned().collect();
    if !all && ids.is_empty() {
        eprintln!("Give notification IDs or --all.");
        return 1;
    }
    let options = if all { json!({"all": true}) } else { json!({"ids": ids}) };
    print_payload(command, options, false)
}

fn cmd_badge(args: &[String]) -> i32 {
    let Some(value) = args.first() else {
        eprintln!("Usage: notiflab badge <number|clear>");
        return 1;
    };
    let count = if value == "clear" { 0 } else { value.parse().unwrap_or(-1) };
    if count < 0 {
        eprintln!("Badge must be a number or clear.");
        return 1;
    }
    print_payload("badge", json!({"count": count}), false)
}

fn cmd_open(args: &[String]) -> i32 {
    let mut options = json!({});
    if let Some(first) = args.first() {
        if ["activity", "delivered", "scheduled", "diagnostics"].contains(&first.as_str()) {
            options["view"] = json!(first);
        } else {
            options["template"] = json!(first);
        }
    }
    print_payload("open", options, false)
}

fn cmd_simple(command: &str) -> i32 {
    print_payload(command, json!({}), false)
}

fn print_payload(command: &str, options: Value, json_out: bool) -> i32 {
    match call(command, options) {
        Ok(payload) => {
            if json_out || command != "remove" && command != "cancel" && command != "badge" && command != "open" && command != "test" && command != "restart-nc" {
                println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
            }
            0
        }
        Err(error) => {
            eprintln!("error: {error}");
            2
        }
    }
}

fn parse_send(args: &[String]) -> Result<Value, String> {
    let mut options = json!({});
    let mut words = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        let mut take = |index: &mut usize| -> Result<String, String> {
            *index += 1;
            args.get(*index).cloned().ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "-t" | "--title" => options["title"] = json!(take(&mut index)?),
            "-s" | "--subtitle" => options["subtitle"] = json!(take(&mut index)?),
            "-m" | "--message" | "--body" => {
                let value = take(&mut index)?;
                let message = if value == "-" {
                    let mut buffer = String::new();
                    std::io::Read::read_to_string(&mut std::io::stdin(), &mut buffer).ok();
                    buffer.trim().to_string()
                } else {
                    value
                };
                options["message"] = json!(message);
            }
            "-T" | "--template" => options["template"] = json!(take(&mut index)?),
            "--sound" => options["sound"] = json!(take(&mut index)?),
            "--silent" | "--no-sound" => options["sound"] = json!("none"),
            "--level" => options["level"] = json!(take(&mut index)?),
            "--passive" => options["level"] = json!("passive"),
            "-g" | "--group" | "--id" => options["group"] = json!(take(&mut index)?),
            "--thread" => options["thread"] = json!(take(&mut index)?),
            "-d" | "--delay" => {
                let value = take(&mut index)?;
                let delay = parse_duration(&value).ok_or_else(|| format!("Invalid delay “{value}”."))?;
                options["delay"] = json!(delay);
            }
            "-n" | "--repeat" => options["repeat"] = json!(take(&mut index)?.parse::<i64>().unwrap_or(1)),
            "--badge" => options["badge"] = json!(take(&mut index)?.parse::<i64>().unwrap_or(0)),
            "-o" | "--open" => options["open"] = json!(take(&mut index)?),
            "--activate" => options["activate"] = json!(take(&mut index)?),
            "-x" | "--exec" => options["exec"] = json!(take(&mut index)?),
            "-w" | "--wait" => options["wait"] = json!(true),
            other if other.starts_with('-') => return Err(format!("Unknown option {other}.")),
            other => words.push(other.to_string()),
        }
        index += 1;
    }
    if options.get("message").is_none() && !words.is_empty() {
        options["message"] = json!(words.join(" "));
    }
    Ok(options)
}

fn call(command: &str, options: Value) -> Result<Value, String> {
    ensure_running()?;
    let mut stream = UnixStream::connect(notification_lab::paths::socket_path()).map_err(|err| err.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(20))).ok();
    let request = Request {
        id: format!("{}", std::process::id()),
        command: command.into(),
        options,
    };
    writeln!(stream, "{}", serde_json::to_string(&request).unwrap()).map_err(|err| err.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|err| err.to_string())?;
    let response: notification_lab::cli::Response = serde_json::from_str(&line).map_err(|err| err.to_string())?;
    Ok(response.payload)
}

fn ensure_running() -> Result<(), String> {
    if UnixStream::connect(notification_lab::paths::socket_path()).is_ok() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let app = exe.with_file_name("notification-lab");
    if !app.exists() {
        return Err("Notification Lab is not running, and the app binary was not found next to notiflab.".into());
    }
    Command::new(app)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(150));
        if UnixStream::connect(notification_lab::paths::socket_path()).is_ok() {
            return Ok(());
        }
    }
    Err("Notification Lab did not respond.".into())
}

fn print_help(topic: Option<&str>) {
    if topic == Some("send") {
        println!("notiflab send [-t TITLE] [-m MESSAGE] [-T TEMPLATE] [--sound NAME] [--delay 5s] [--json]");
        return;
    }
    println!(
        "notiflab {VERSION}: send and inspect notifications through Notification Lab\n\n\
         send  snippet  templates  list  pending  log  status  diagnose  remove  cancel  badge  test  open  help\n\
         Exit codes: 0 ok · 1 error · 2 app unavailable · 3 banner blockers found"
    );
}
