use crate::error::CliError;
use crate::output;

/// The instructions for agents, as `pinv skill` prints them.
const SKILL: &str = include_str!("../SKILL.md");

pub fn print() -> Result<(), CliError> {
    output::write_bytes(SKILL.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use clap::{ArgMatches, CommandFactory as _, FromArgMatches as _};

    use super::*;
    use crate::{Cli, refusal};

    /// The `pinv` commands in the code blocks and the inline code of a Markdown text.
    fn commands(markdown: &str) -> Vec<&str> {
        let mut commands = Vec::new();
        let mut in_block = false;
        for line in markdown.lines() {
            if line.starts_with("```") {
                in_block = !in_block;
            } else if in_block {
                commands.extend(line.starts_with("pinv ").then_some(line));
            } else {
                let inline = line.split('`').skip(1).step_by(2);
                commands.extend(inline.filter(|code| code.starts_with("pinv ")));
            }
        }
        commands
    }

    /// The words of a command line, where single quotes hold one together.
    fn words(command: &str) -> Vec<String> {
        let mut words = vec![String::new()];
        let mut quoted = false;
        for c in command.chars() {
            match c {
                '\'' => quoted = !quoted,
                ' ' if !quoted => words.push(String::new()),
                c => words.last_mut().expect("never empty").push(c),
            }
        }
        assert!(!quoted, "a quote is not closed in: {command}");
        words
    }

    /// The names of the command and the action that were given, such as `item edit`.
    fn action(matches: &ArgMatches) -> String {
        let (name, inner) = matches.subcommand().expect("a command is required");
        match inner.subcommand_name() {
            Some(action) => format!("{name} {action}"),
            None => name.to_owned(),
        }
    }

    /// Every command with each of its actions, named as [`action`] does.
    fn actions() -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for command in Cli::command().get_subcommands() {
            let name = command.get_name();
            if !command.has_subcommands() {
                names.insert(name.to_owned());
            }
            for action in command.get_subcommands() {
                names.insert(format!("{name} {}", action.get_name()));
            }
        }
        names
    }

    #[test]
    fn the_skill_shows_every_action_and_its_commands_parse() {
        let mut shown = BTreeSet::new();
        for command in commands(SKILL) {
            let matches = Cli::command()
                .try_get_matches_from(words(command))
                .unwrap_or_else(|error| panic!("{command}: {error}"));
            let cli = Cli::from_arg_matches(&matches).unwrap();
            assert_eq!(refusal(&cli, false), None, "{command}");
            shown.insert(action(&matches));
        }

        let mut expected = actions();
        expected.remove("skill");
        assert_eq!(shown, expected);
    }
}
