#[derive(Debug)]
pub enum YerbaError {
  ParseError(String),
  IoError(std::io::Error),
  SelectorNotFound(String),
  AmbiguousSelector(String, usize),
  InvalidCondition(String, String),
  NotASequence(String),
  FlowCollectionNotWritable(String),
  IndexOutOfBounds(usize, usize),
  UnknownKeys(Vec<String>),
  DuplicateValues(Vec<crate::DuplicateInfo>),
  ControlCharacters(Vec<crate::ControlCharacter>),
  #[cfg(feature = "schema")]
  SchemaValidation(Vec<crate::schema::ValidationError>),
  DuplicateKey {
    key: String,
    first_line: usize,
    duplicate_line: usize,
    line_content: String,
  },
}

impl std::fmt::Display for YerbaError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      YerbaError::ParseError(msg) => write!(f, "parse error: {}", msg),
      YerbaError::IoError(err) => write!(f, "io error: {}", err),
      YerbaError::SelectorNotFound(selector) => write!(f, "selector not found: {}", selector),
      YerbaError::NotASequence(selector) => write!(f, "not a sequence: {}", selector),

      YerbaError::FlowCollectionNotWritable(selector) => {
        write!(
          f,
          "cannot write to \"{}\": flow collections are not writable yet. Convert it to block style first, with `collection_style` or `yerba collection-style`",
          selector
        )
      }

      YerbaError::AmbiguousSelector(selector, count) => {
        write!(
          f,
          "selector \"{}\" matched {} nodes (expected 1). Use --all to update all matches",
          selector, count
        )
      }

      YerbaError::InvalidCondition(condition, reason) => {
        write!(f, "invalid condition \"{}\": {}", condition, reason)
      }

      YerbaError::DuplicateKey {
        key,
        first_line,
        duplicate_line,
        line_content,
      } => {
        write!(
          f,
          "duplicate key \"{}\" on line {} (first defined on line {})\n\n    {} | {}",
          key,
          duplicate_line,
          first_line,
          duplicate_line,
          line_content.trim()
        )
      }

      YerbaError::DuplicateValues(duplicates) => {
        let noun = if duplicates.len() == 1 { "duplicate" } else { "duplicates" };
        let details: Vec<String> = duplicates
          .iter()
          .map(|duplicate| format!("\"{}\" (line {})", duplicate.value, duplicate.line))
          .collect();

        write!(f, "found {} {}: {}", duplicates.len(), noun, details.join(", "))
      }

      YerbaError::ControlCharacters(found) => {
        let noun = if found.len() == 1 { "character" } else { "characters" };
        let details: Vec<String> = found.iter().map(|control| format!("    {}", control)).collect();

        write!(
          f,
          "found {} control {} that YAML parsers reject:\n{}\n\n  Control characters must be removed, or escaped as \\xNN inside a double-quoted value.\n",
          found.len(),
          noun,
          details.join("\n")
        )
      }

      YerbaError::IndexOutOfBounds(index, length) => {
        write!(f, "index {} out of bounds (length {})", index, length)
      }

      #[cfg(feature = "schema")]
      YerbaError::SchemaValidation(errors) => {
        let details: Vec<String> = errors.iter().map(|error| error.to_string()).collect();

        write!(f, "schema validation failed:\n{}", details.join("\n"))
      }

      YerbaError::UnknownKeys(keys) => {
        let suggestion = keys.iter().map(|key| format!("\"{}\"", key)).collect::<Vec<_>>().join(", ");

        write!(
          f,
          "found keys not listed in sort order: {}\n\n  Add them to your sort order or Yerbafile:\n    {}\n",
          keys.join(", "),
          suggestion
        )
      }
    }
  }
}

impl From<std::io::Error> for YerbaError {
  fn from(err: std::io::Error) -> Self {
    YerbaError::IoError(err)
  }
}

pub struct GitHubAnnotation {
  pub level: &'static str,
  pub file: String,
  pub line: Option<usize>,
  pub message: String,
}

impl std::fmt::Display for GitHubAnnotation {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let message = self.message.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A");

    match self.line {
      Some(line) => write!(f, "::{}file={},line={}::{}", self.level, self.file, line, message),
      None => write!(f, "::{}file={}::{}", self.level, self.file, message),
    }
  }
}

pub trait GitHubAnnotations {
  fn github_annotations(&self, file: &str) -> Vec<GitHubAnnotation>;
}

impl GitHubAnnotations for YerbaError {
  fn github_annotations(&self, file: &str) -> Vec<GitHubAnnotation> {
    match self {
      YerbaError::DuplicateValues(duplicates) => duplicates
        .iter()
        .map(|duplicate| GitHubAnnotation {
          level: "error ",
          file: file.to_string(),
          line: Some(duplicate.line),
          message: format!("duplicate: \"{}\"", duplicate.value),
        })
        .collect(),

      #[cfg(feature = "schema")]
      YerbaError::SchemaValidation(errors) => errors
        .iter()
        .map(|error| GitHubAnnotation {
          level: "error ",
          file: file.to_string(),
          line: error.line,
          message: error.to_string(),
        })
        .collect(),

      YerbaError::ControlCharacters(found) => found
        .iter()
        .map(|control| GitHubAnnotation {
          level: "error ",
          file: file.to_string(),
          line: Some(control.line),
          message: format!(
            "control character U+{:04X} at column {}",
            control.character as u32,
            control.character_column + 1
          ),
        })
        .collect(),

      YerbaError::DuplicateKey { key, duplicate_line, .. } => vec![GitHubAnnotation {
        level: "error ",
        file: file.to_string(),
        line: Some(*duplicate_line),
        message: format!("duplicate key: \"{}\"", key),
      }],

      _ => vec![GitHubAnnotation {
        level: "error ",
        file: file.to_string(),
        line: None,
        message: self.to_string(),
      }],
    }
  }
}
