//! Words of the person's that only a browser may read: a private detail on its way from the window it was typed in to the page.

use std::{fmt, sync::Arc};

use zeroize::Zeroizing;

/// Private words. Printed they say `(private)`, they cannot be written to a file or a request (there is no `Serialize`), and
/// they are wiped when the last holder lets go: a clone holds the same words, and makes no copy of them in memory.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Sealed(Arc<Zeroizing<String>>);

impl Sealed {
    /// The words themselves, for the browser that types them and for what takes them out of a page's text.
    pub fn open(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<String> for Sealed {
    fn from(words: String) -> Self {
        Self(Arc::new(Zeroizing::new(words)))
    }
}

impl From<Zeroizing<String>> for Sealed {
    fn from(words: Zeroizing<String>) -> Self {
        Self(Arc::new(words))
    }
}

impl From<&str> for Sealed {
    fn from(words: &str) -> Self {
        words.to_owned().into()
    }
}

impl fmt::Debug for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(private)")
    }
}

/// Holds at compile time that a type cannot be written to a file or a request.
#[cfg(test)]
macro_rules! never_saved {
    ($kind:ty) => {{
        trait Unsaved<Which> {
            fn holds() {}
        }
        impl<T> Unsaved<()> for T {}
        struct Saved;
        impl<T: serde::Serialize> Unsaved<Saved> for T {}
        // Two answers for a type that can be saved, so it does not compile.
        <$kind as Unsaved<_>>::holds();
    }};
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::answers::Reply;
    use crate::mission::{AskAnswer, AskId, DetailReply, FormId, FormReply, Intent, RunCommand};

    #[test]
    fn no_type_that_carries_private_words_prints_them() {
        let words = || Sealed::from("KT 40-118");
        let (key, label) = (|| "licence".to_owned(), || "Licence number".to_owned());
        let answer = AskAnswer::Detail { text: "KT 40-118".into(), private: true };
        for printed in [
            format!("{:?}", words()),
            format!("{:?}", Some(vec![("licence", words())])),
            format!("{:?}", Reply::Private { key: key(), label: label(), value: words() }),
            format!("{:?}", DetailReply::Private { key: key(), label: label(), value: words() }),
            format!("{:?}", RunCommand::Private { id: "q1".into(), key: key(), label: label(), value: words() }),
            format!("{:?}", RunCommand::Form { id: FormId::default(), reply: FormReply::Fill { values: vec![("1".into(), words())] } }),
            format!("{answer:?}"),
            format!("{:#?}", Intent::Answer { ask: AskId::default(), answer: answer.clone() }),
        ] {
            assert!(printed.contains("(private)") && !printed.contains("40-118"), "{printed}");
        }
        assert_eq!(format!("{:?}", AskAnswer::Text { text: "At home".into() }), "Text { text: \"At home\" }");
    }

    #[test]
    fn what_carries_them_cannot_be_saved() {
        never_saved!(Sealed);
        never_saved!(Reply);
        never_saved!(DetailReply);
        never_saved!(RunCommand);
        never_saved!(FormReply);
    }

    #[test]
    fn a_clone_holds_the_same_words_and_no_copy_of_them() {
        let words = Sealed::from("4711".to_owned());
        let held = words.clone();
        assert_eq!(held.open().as_ptr(), words.open().as_ptr());
        assert_eq!((held.open(), held == words, held.is_empty()), ("4711", true, false));
        assert_ne!(held, Sealed::from("4712"));
        assert!(Sealed::default().is_empty());
    }
}
