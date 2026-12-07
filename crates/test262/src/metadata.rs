//! The YAML front matter of a test262 test (`/*--- ... ---*/`). test262 uses a narrow YAML subset, so only the keys
//! the runner needs are read: lists as `[a, b]` or as `- a` lines, and the `negative` mapping.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub includes: Vec<String>,
    pub flags: Vec<String>,
    pub features: Vec<String>,
    pub negative: Option<Negative>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Negative {
    pub phase: String,
    pub error: String,
}

impl Metadata {
    pub fn has_flag(&self, flag: &str) -> bool {
        self.flags.iter().any(|candidate| candidate == flag)
    }
}

pub fn parse(source: &str) -> Result<Metadata, String> {
    let start = source
        .find("/*---")
        .ok_or("the test has no front matter (`/*---`)")?
        + "/*---".len();
    let end = source[start..]
        .find("---*/")
        .ok_or("the front matter is not closed (`---*/`)")?
        + start;

    let mut metadata = Metadata::default();
    let mut lines = source[start..end].lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim().is_empty() || line.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        let mut block = Vec::new();
        while let Some(next) = lines.peek() {
            if !next.trim().is_empty() && !next.starts_with(char::is_whitespace) {
                break;
            }
            block.push(next.trim());
            lines.next();
        }
        match key.trim() {
            "includes" => metadata.includes = list(value, &block)?,
            "flags" => metadata.flags = list(value, &block)?,
            "features" => metadata.features = list(value, &block)?,
            "negative" => metadata.negative = Some(negative(&block)?),
            _ => {}
        }
    }
    Ok(metadata)
}

fn list(value: &str, block: &[&str]) -> Result<Vec<String>, String> {
    if value.starts_with('[') {
        let mut text = value.to_owned();
        for line in block {
            text.push(' ');
            text.push_str(line);
        }
        let inner = text
            .strip_prefix('[')
            .and_then(|rest| rest.split(']').next())
            .filter(|_| text.contains(']'))
            .ok_or_else(|| format!("the list `{value}` is not closed"))?;
        return Ok(inner
            .split(',')
            .map(item)
            .filter(|item| !item.is_empty())
            .collect());
    }
    if !value.is_empty() {
        return Err(format!("`{value}` is not a list"));
    }
    Ok(block
        .iter()
        .filter_map(|line| line.strip_prefix('-'))
        .map(item)
        .filter(|item| !item.is_empty())
        .collect())
}

fn item(text: &str) -> String {
    let text = text.split(" #").next().unwrap_or_default().trim();
    text.trim_matches(|c| c == '"' || c == '\'').to_owned()
}

fn negative(block: &[&str]) -> Result<Negative, String> {
    let mut phase = None;
    let mut error = None;
    for line in block {
        if let Some((key, value)) = line.split_once(':') {
            match key.trim() {
                "phase" => phase = Some(item(value)),
                "type" => error = Some(item(value)),
                _ => {}
            }
        }
    }
    match (phase, error) {
        (Some(phase), Some(error)) => Ok(Negative { phase, error }),
        _ => Err("`negative` needs a `phase` and a `type`".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn flow_lists_are_read() {
        let metadata = parse(
            "/*---\ndescription: x\nincludes: [compareArray.js, propertyHelper.js]\n\
             flags: [onlyStrict]\nfeatures: [let, arrow-function]\n---*/\n",
        )
        .unwrap();

        assert_eq!(
            metadata.includes,
            strings(&["compareArray.js", "propertyHelper.js"])
        );
        assert_eq!(metadata.flags, strings(&["onlyStrict"]));
        assert_eq!(metadata.features, strings(&["let", "arrow-function"]));
        assert_eq!(metadata.negative, None);
        assert!(metadata.has_flag("onlyStrict"));
        assert!(!metadata.has_flag("noStrict"));
    }

    #[test]
    fn block_lists_are_read() {
        let metadata =
            parse("/*---\nincludes:\n  - assert.js\n  - sta.js # core\nflags: []\n---*/").unwrap();

        assert_eq!(metadata.includes, strings(&["assert.js", "sta.js"]));
        assert!(metadata.flags.is_empty());
    }

    #[test]
    fn a_flow_list_may_span_lines() {
        let metadata = parse("/*---\nfeatures: [let,\n  const]\n---*/").unwrap();

        assert_eq!(metadata.features, strings(&["let", "const"]));
    }

    #[test]
    fn negative_tests_name_phase_and_error() {
        let metadata =
            parse("/*---\nnegative:\n  phase: parse\n  type: SyntaxError\nflags: [raw]\n---*/")
                .unwrap();

        assert_eq!(
            metadata.negative,
            Some(Negative {
                phase: "parse".to_owned(),
                error: "SyntaxError".to_owned()
            })
        );
        assert_eq!(metadata.flags, strings(&["raw"]));
    }

    #[test]
    fn block_scalars_are_skipped() {
        let metadata = parse(
            "/*---\ninfo: |\n  flags: [noStrict]\n  features: [class]\ndescription: >\n  a: b\n---*/",
        )
        .unwrap();

        assert_eq!(metadata, Metadata::default());
    }

    #[test]
    fn a_test_without_front_matter_is_an_error() {
        assert!(parse("assert(true);").is_err());
        assert!(parse("/*---\nflags: [raw]\n").is_err());
    }

    #[test]
    fn malformed_values_are_errors() {
        assert!(parse("/*---\nflags: [raw\n---*/").is_err());
        assert!(parse("/*---\nflags: raw\n---*/").is_err());
        assert!(parse("/*---\nnegative:\n  phase: parse\n---*/").is_err());
    }
}
