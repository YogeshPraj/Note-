#![allow(clippy::unwrap_used)]
use super::*;
use std::{cell::RefCell, rc::Rc};

fn request() -> FileRequest {
    FileRequest::new("Save", vec![FileFilter::new("Images", &["*.png", "*.jpg"]), FileFilter::new("All files", &["*"])])
}

#[test]
fn malformed_filters_and_out_of_range_selections_are_rejected() {
    assert!(request().validate().is_ok());
    let mut invalid = request();
    invalid.filter = 2;
    assert!(matches!(invalid.validate(), Err(UiError::InvalidInput(_))));
    for (label, patterns) in [("", vec!["*"]), ("bad|label", vec!["*"]), ("Images", vec![]), ("Images", vec![""]), ("Images", vec!["*.png;*.jpg"])] {
        let invalid = FileRequest::new("Save", vec![FileFilter::new(label, &patterns)]);
        assert!(matches!(invalid.validate(), Err(UiError::InvalidInput(_))));
    }
}

#[derive(Default)]
struct Pending {
    request: RefCell<Option<(Request, Completion)>>,
}

impl Dialogs for Pending {
    fn present(&self, (): &mut (), request: Request, complete: Completion) {
        assert!(self.request.borrow().is_none());
        *self.request.borrow_mut() = Some((request, complete));
    }
}

#[test]
fn completion_can_arrive_after_present_returns_without_a_gui_runtime() {
    let backend = Pending::default();
    let observed = Rc::new(RefCell::new(None));
    let result = observed.clone();
    backend.present(&mut (), Request::Folder { title: "Library".into() }, Box::new(move |reply| *result.borrow_mut() = Some(reply)));
    assert!(observed.borrow().is_none());
    let (request, complete) = backend.request.borrow_mut().take().unwrap();
    assert!(matches!(request, Request::Folder { .. }));
    complete(Ok(Response::Folder(None)));
    assert_eq!(*observed.borrow(), Some(Ok(Response::Folder(None))));
}
