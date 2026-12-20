use std::{collections::BTreeSet, path::Path};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{Note, Progress};
use crate::{brain::tags_in, error::Error};

pub(super) fn note(path: &Path, text: String, progress: &Progress) -> Result<Note, Error> {
    let (mut heading, mut title) = (None, None);
    let mut prose = String::new();
    let mut excluded = false;
    for event in Parser::new_ext(&text, Options::ENABLE_YAML_STYLE_METADATA_BLOCKS) {
        progress.check()?;
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_)) => {
                excluded = true;
                prose.push('\n');
            }
            Event::End(TagEnd::CodeBlock | TagEnd::MetadataBlock(_)) => excluded = false,
            Event::Start(Tag::Heading { .. }) if title.is_none() => heading = Some(String::new()),
            Event::End(TagEnd::Heading(_)) => {
                title = title.or_else(|| heading.take().filter(|h| !h.is_empty()));
                prose.push('\n');
            }
            Event::Text(value) if !excluded => {
                prose.push_str(&value);
                if let Some(heading) = &mut heading {
                    heading.push_str(&value);
                }
            }
            Event::Code(value) => {
                prose.push('x');
                if let Some(heading) = &mut heading {
                    heading.push_str(&value);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                prose.push('\n');
                if let Some(heading) = &mut heading {
                    heading.push(' ');
                }
            }
            Event::End(TagEnd::Paragraph | TagEnd::Item) => prose.push('\n'),
            _ => {}
        }
    }
    let title = title.unwrap_or_else(|| path.file_stem().unwrap_or(path.as_os_str()).to_string_lossy().into_owned());
    let tags: BTreeSet<_> = tags_in(&prose).into_iter().collect();
    Ok(Note { path: path.to_path_buf(), title, tags: tags.into_iter().collect(), text })
}
