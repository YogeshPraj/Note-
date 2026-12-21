use super::{CANCEL, DISCARD, NO, OK, SAVE, YES, files, message_box};
use crate::contract::{
    dialog::{self, Buttons, Completion, FileRequest, FileSelection, Message, Request, Response},
    error::{Result, UiError},
};
use wxdragon::prelude::*;

#[derive(Debug, Clone, Copy)]
pub struct WxDialogs<'a, W: WxWidget> {
    owner: &'a W,
}

impl<'a, W: WxWidget> WxDialogs<'a, W> {
    pub fn new(owner: &'a W) -> Self {
        Self { owner }
    }

    /// # Errors
    /// Returns detached-owner, invalid-request or native-dialog failures; cancellation is `None`.
    pub fn open_files(&self, request: &FileRequest) -> Result<Option<Vec<std::path::PathBuf>>> {
        files::open(self.owner, request)
    }
    /// # Errors
    /// Returns detached-owner, invalid-request or native-dialog failures; cancellation is `None`.
    pub fn save_file(&self, request: &FileRequest) -> Result<Option<FileSelection>> {
        files::save(self.owner, request)
    }

    /// # Errors
    /// Returns detached-owner or native-dialog failures; cancellation is `None`.
    pub fn folder(&self, title: &str) -> Result<Option<std::path::PathBuf>> {
        crate::backend::ensure(self.owner)?;
        super::pickers::folder(self.owner, title)
    }
    /// Blocking compatibility for the existing wx workspace host. Portable callers use `Dialogs::present`.
    /// # Errors
    /// Returns detached-owner, invalid-input and native-dialog failures separately from cancellation.
    pub fn run(&self, request: Request) -> Result<Response> {
        crate::backend::ensure(self.owner)?;
        match request {
            Request::Message(message) => self.message(&message).map(Response::Message),
            Request::Open(request) => self.open_files(&request).map(Response::Files),
            Request::Save(request) => self.save_file(&request).map(Response::Saved),
            Request::Folder { title } => self.folder(&title).map(Response::Folder),
            Request::Choice { title, prompt, choices } => super::pickers::choice(self.owner, &title, &prompt, &choices).map(Response::Choice),
            Request::Colour(start) => super::pickers::colour(self.owner, start).map(Response::Colour),
            Request::Font { face, points } => super::pickers::font(self.owner, &face, points).map(Response::Font),
        }
    }

    /// # Errors
    /// Returns an error when the owner has been destroyed or the message box returns an unknown result.
    pub fn message(&self, message: &Message) -> Result<dialog::Reply> {
        crate::backend::ensure(self.owner)?;
        let (choices, default, cancel): (&[_], _, _) = match message.buttons {
            Buttons::Ok => (&[OK], ID_OK, ID_OK),
            Buttons::YesNo { safe_no } => (&[NO, YES], if safe_no { ID_NO } else { ID_YES }, ID_NO),
            Buttons::YesNoCancel => (&[CANCEL, NO, YES], ID_YES, ID_CANCEL),
            Buttons::SaveDiscardCancel => (&[CANCEL, DISCARD, SAVE], ID_YES, ID_CANCEL),
        };
        match message_box::show(self.owner, &message.title, &message.text, Some(message.icon), choices, default, cancel) {
            ID_OK => Ok(dialog::Reply::Ok),
            ID_YES => Ok(dialog::Reply::Yes),
            ID_NO => Ok(dialog::Reply::No),
            ID_CANCEL => Ok(dialog::Reply::Cancel),
            code => Err(UiError::Backend { operation: "Showing a message", detail: format!("Unexpected result {code}") }),
        }
    }
}

impl<W: WxWidget> dialog::Dialogs for WxDialogs<'_, W> {
    fn present(&self, (): &mut (), request: Request, complete: Completion) {
        complete(self.run(request));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    struct Detached;
    impl WxWidget for Detached {
        fn handle_ptr(&self) -> *mut wxdragon_sys::wxd_Window_t {
            std::ptr::null_mut()
        }
        fn is_valid(&self) -> bool {
            false
        }
    }

    #[test]
    fn destroyed_owners_complete_with_an_error_before_opening_a_native_dialog() {
        let observed = Rc::new(RefCell::new(None));
        let result = observed.clone();
        dialog::Dialogs::present(
            &WxDialogs::new(&Detached),
            &mut (),
            Request::Folder { title: "Library".into() },
            Box::new(move |reply| *result.borrow_mut() = Some(reply)),
        );
        assert_eq!(*observed.borrow(), Some(Err(UiError::Detached)));
        assert_eq!(WxDialogs::new(&Detached).open_files(&FileRequest::new("Open", vec![])), Err(UiError::Detached));
    }
}
