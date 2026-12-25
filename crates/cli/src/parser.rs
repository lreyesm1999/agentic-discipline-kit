//! The two command lines, built from the reviewed snapshot of v2's (`tests/cli_surface.json`):
//! names, options, defaults, choices and help come from one place.

use clap::builder::{PossibleValuesParser, ValueParser};
use clap::{Arg, ArgAction, Command, value_parser};
use serde_json::Value;
use std::path::PathBuf;

const SURFACE: &str = include_str!("../../../tests/cli_surface.json");

/// The parser of `program`, `agentic` or `agentic-discipline`.
pub fn parser(program: &str) -> Command {
    let surface: Value = serde_json::from_str(SURFACE).expect("the snapshot is JSON");
    command(program, &surface[program])
        // argparse takes any unambiguous start of an option.
        .infer_long_args(true)
        .version(env!("CARGO_PKG_VERSION"))
        .disable_help_subcommand(true)
}

fn words(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn command(name: &str, surface: &Value) -> Command {
    let mut command = Command::new(name.to_owned()).infer_long_args(true);
    if let Some(about) = words(&surface["description"]).or_else(|| words(&surface["help"])) {
        command = command.about(about);
    }
    for argument in surface["arguments"].as_array().into_iter().flatten() {
        if argument["action"] != "_VersionAction" {
            command = command.arg(option(argument));
        }
    }
    let nested = &surface["subcommands"];
    if let Some(children) = nested["commands"].as_object() {
        command = command
            .subcommand_required(true)
            .arg_required_else_help(false);
        for (name, child) in children {
            command = command.subcommand(self::command(name, child));
        }
    }
    command
}

fn option(surface: &Value) -> Arg {
    let name = words(&surface["dest"]).expect("an argument has a name");
    let mut arg = Arg::new(name);
    for spelling in surface["options"].as_array().into_iter().flatten() {
        let spelling = spelling.as_str().expect("an option is text");
        arg = match spelling.strip_prefix("--") {
            Some(long) => arg.long(long.to_owned()),
            None => arg.short(spelling.chars().nth(1).expect("a letter")),
        };
    }
    if let Some(help) = words(&surface["help"]) {
        arg = arg.help(help);
    }
    if let Some(shown) = words(&surface["metavar"]) {
        arg = arg.value_name(shown);
    }
    match surface["action"].as_str() {
        Some("_StoreTrueAction") => return arg.action(ArgAction::SetTrue),
        Some("_StoreFalseAction") => return arg.action(ArgAction::SetFalse),
        Some("_StoreAction") => {}
        Some("_AppendAction") => arg = arg.action(ArgAction::Append),
        other => panic!("the snapshot has an action this parser does not know: {other:?}"),
    }
    let positional = surface["options"].as_array().is_none_or(Vec::is_empty);
    arg = arg
        .required(surface["required"] == true && surface["nargs"] != "?")
        .allow_negative_numbers(true)
        .value_parser(kind(surface));
    if positional {
        arg = arg.num_args(if surface["nargs"] == "?" {
            0..=1
        } else {
            1..=1
        });
    }
    match &surface["default"] {
        Value::Null => arg,
        Value::Array(_) => arg,
        Value::String(cwd) if cwd == "<cwd>" => {
            arg.default_value(std::env::current_dir().unwrap_or_default().into_os_string())
        }
        Value::String(text) => arg.default_value(text.clone()),
        number => arg.default_value(number.to_string()),
    }
}

fn kind(surface: &Value) -> ValueParser {
    if let Some(choices) = surface["choices"].as_array() {
        let choices = choices.iter().filter_map(words);
        return PossibleValuesParser::new(choices.collect::<Vec<_>>()).into();
    }
    match surface["type"].as_str() {
        None => value_parser!(String),
        Some("Path") => value_parser!(PathBuf),
        Some("int") => value_parser!(i64).into(),
        Some("float") => value_parser!(f64).into(),
        Some(other) => panic!("the snapshot has a type this parser does not know: {other}"),
    }
}
