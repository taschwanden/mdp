use anyhow::Result;
use chrono::{NaiveDate, Utc};

use super::config::{TasksConfig, TaskFilterType, TaskOrderingCriterion};
use crate::{
    commands::io::{FileReader, OutputWriter},
    models::{MarkdownTokenizer, TaskStatus, Token},
};

pub fn run<T, R>(
    config: TasksConfig,
    tokenizer: T,
    reader: R,
    writers: Vec<Box<dyn OutputWriter>>,
) -> Result<()>
where
    T: MarkdownTokenizer,
    R: FileReader,
{
    let markdown_string = reader.read(config.input_path.clone())?;
    let tokens = tokenizer.tokenize(&markdown_string)?;

    let tasks = tasks_from_tokens(tokens);
    let tasks = filter_tasks(tasks, config.filter);
    let tasks = order_tasks(tasks, config.ordering);
    let task_strings = tasks_as_strings(tasks);

    let output_string = task_strings.join("\n");
    for writer in writers {
        writer.write_output(&output_string)?;
    }

    Ok(())
}

#[derive(Clone, Debug)]
struct Task<'a> {
    content: Vec<Token<'a>>,
    status: TaskStatus,
    /// Text of the H1 heading the task is located under.
    heading: Option<String>,
}

impl<'a> Task<'a> {
    fn is_finished(&self) -> bool {
        match self.status {
            TaskStatus::Done => true,
            _ => false,
        }
    }

    fn is_unfinished(&self) -> bool {
        !self.is_finished()
    }

    fn urgency(&self) -> usize {
        match self.status {
            TaskStatus::Done => 0,
            TaskStatus::Review => 10,
            TaskStatus::Doing => 20,
            TaskStatus::Todo => 30,
            TaskStatus::TodoUntil(d) => {
                let today: NaiveDate = Utc::now().naive_utc().into();
                let days_until = (d - today).num_days();
                let urgency = if days_until > 0 {
                    days_until * 10
                } else {
                    days_until.abs() * 100
                };
                30 + urgency as usize
            }
        }
    }
}

fn tasks_from_tokens(tokens: Vec<Token>) -> Vec<Task> {
    let mut tasks = vec![];
    let mut current_heading: Option<String> = None;

    for token in tokens {
        match token {
            Token::HeadingH1(content) => {
                // Trimming also removes the `\r` left over from CRLF line endings.
                let heading = tokens_as_string(&content).trim().to_owned();
                current_heading = Some(heading).filter(|h| !h.is_empty());
            }
            Token::Task { content, status } => tasks.push(Task {
                content,
                status,
                heading: current_heading.clone(),
            }),
            _ => {}
        }
    }

    tasks
}

fn filter_tasks(tasks: Vec<Task>, filter: TaskFilterType) -> Vec<Task> {
    match filter {
        TaskFilterType::All => tasks,
        TaskFilterType::Finished => tasks.iter().filter(|t| t.is_finished()).cloned().collect(),
        TaskFilterType::Unfinished => tasks
            .iter()
            .filter(|t| t.is_unfinished())
            .cloned()
            .collect(),
    }
}

fn order_tasks(tasks: Vec<Task>, ordering: TaskOrderingCriterion) -> Vec<Task> {
    match ordering {
        TaskOrderingCriterion::Occurence => tasks,
        TaskOrderingCriterion::Urgency => {
            let mut ordered_tasks = tasks.clone();
            ordered_tasks.sort_by_key(|t| t.urgency());
            ordered_tasks
        }
    }
}

fn tasks_as_strings(tasks: Vec<Task>) -> Vec<String> {
    tasks
        .iter()
        .map(|t| {
            let content = tokens_as_string(&t.content);
            match &t.heading {
                Some(heading) => format!("{}: [{}] {}", t.status, heading, content),
                None => format!("{}: {}", t.status, content),
            }
        })
        .collect()
}

fn tokens_as_string(tokens: &[Token]) -> String {
    tokens.iter().map(|t| t.to_markdown_string()).collect()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use test_case::test_case;

    use super::*;
    use crate::markdown::MDPMarkdownTokenizer;

    fn task_strings(markdown: &str) -> Vec<String> {
        let tokens = MDPMarkdownTokenizer {}.tokenize(markdown).unwrap();
        tasks_as_strings(tasks_from_tokens(tokens))
    }

    #[test_case("TODO"; "todo")]
    #[test_case("TODO UNTIL 2023-10-10"; "todo until")]
    #[test_case("DOING"; "doing")]
    #[test_case("REVIEW"; "review")]
    #[test_case("DONE"; "done")]
    fn test_heading_is_shown_for_all_task_types(status: &str) {
        let markdown = format!("# 2022-11-03\n\n{}: Clean room", status);
        assert_eq!(
            task_strings(&markdown),
            vec![format!("{}: [2022-11-03] Clean room", status)]
        );
    }

    #[test]
    fn test_tasks_get_the_h1_they_are_located_under() {
        let markdown = "# 2022-11-02\n\n## Home\n\nDONE: a\n\n# 2022-11-03\n\nTODO: b";
        assert_eq!(
            task_strings(markdown),
            vec!["DONE: [2022-11-02] a", "TODO: [2022-11-03] b"]
        );
    }

    #[test]
    fn test_task_without_h1_has_no_heading() {
        assert_eq!(task_strings("## Home\n\nTODO: a"), vec!["TODO: a"]);
    }

    #[test]
    fn test_crlf_heading_is_trimmed() {
        assert_eq!(
            task_strings("# 2022-11-03\r\n\r\nTODO: a"),
            vec!["TODO: [2022-11-03] a"]
        );
    }
}
