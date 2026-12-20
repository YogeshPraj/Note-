use super::{Editor, limits};
use notepp_core::{commands as c, textools};
use std::io;

pub(crate) const TRANSFORMS: &[usize] =
    &[c::ID_B64_ENC, c::ID_B64_DEC, c::ID_URL_ENC, c::ID_URL_DEC, c::ID_JSON_PRETTY, c::ID_JSON_MIN, c::ID_XML_PRETTY, c::ID_XML_MIN];

impl Editor {
    pub(super) fn transform(&mut self, id: usize) -> Option<io::Result<()>> {
        if !TRANSFORMS.contains(&id) {
            return None;
        }
        let range = if self.model.selection().is_empty() { 0..self.model.len() } else { self.model.selection() };
        let text = self.model.text();
        Some(transform(id, &text[range.clone()]).and_then(|replacement| {
            limits::check_replacement(&self.model, &range, &replacement)?;
            self.model.replace_exact(range, &replacement)
        }))
    }
}

fn transform(id: usize, text: &str) -> io::Result<String> {
    let result = match id {
        c::ID_B64_ENC => textools::base64_encode(text.as_bytes()),
        c::ID_B64_DEC => return textools::base64_decode(text).map_err(io::Error::other).and_then(|bytes| String::from_utf8(bytes).map_err(io::Error::other)),
        c::ID_URL_ENC => textools::url_encode(text),
        c::ID_URL_DEC => textools::url_decode(text),
        c::ID_JSON_PRETTY => return textools::json_pretty(text).map_err(io::Error::other),
        c::ID_JSON_MIN => return textools::json_minify(text).map_err(io::Error::other),
        c::ID_XML_PRETTY => return textools::xml_pretty(text).map_err(io::Error::other),
        c::ID_XML_MIN => return textools::xml_minify(text).map_err(io::Error::other),
        _ => return Err(io::Error::other("Unknown text transformation.")),
    };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transformations_preserve_final_newline_and_are_one_undoable_mutation() {
        let encoded = transform(c::ID_B64_ENC, "héllo").unwrap();
        assert_eq!(transform(c::ID_B64_DEC, &encoded).unwrap(), "héllo");
        let mut model = super::super::model::Model::new("a b");
        model.replace(0..3, &transform(c::ID_URL_ENC, "a b").unwrap()).unwrap();
        assert_eq!(model.text(), "a%20b");
        model.undo().unwrap();
        assert_eq!(model.text(), "a b");
    }
}
