//! The language the window speaks.
//!
//! There are two languages and the choice of one of them: the reader can
//! ask for English, for Chinese, or for the language of the machine the
//! window runs on. The last one is asked of the system, because the window
//! does not know it by itself.
//!
//! The choice is a thing about the window and not about the model, so it
//! is kept in the window and not in the session, and there is nothing to
//! undo about it.

/// The language the window is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// The language of the machine the window runs on.
    System,
    /// English.
    English,
    /// Chinese.
    Chinese,
}

impl Language {
    /// Every language, in the order the settings show them.
    pub const ALL: [Language; 3] = [Language::System, Language::English, Language::Chinese];

    /// The name the command line uses.
    pub fn name(self) -> &'static str {
        match self {
            Language::System => "system",
            Language::English => "english",
            Language::Chinese => "chinese",
        }
    }

    /// The language with this name, if there is one.
    pub fn from_name(name: &str) -> Option<Language> {
        Language::ALL
            .into_iter()
            .find(|language| language.name().eq_ignore_ascii_case(name))
    }

    /// The language this choice stands for.
    ///
    /// The system stands for the language of the machine, and the two
    /// others stand for themselves.
    pub fn resolve(self, system: Language) -> Language {
        match self {
            Language::System => system,
            other => other,
        }
    }

    /// The language of the machine the window runs on.
    ///
    /// A machine that says it speaks Chinese gets Chinese, and every
    /// other machine gets English: English is the language the program is
    /// written in, and a machine that says nothing is taken to speak it.
    pub fn system() -> Language {
        match sys_locale::get_locale() {
            Some(locale) if locale.starts_with("zh") => Language::Chinese,
            _ => Language::English,
        }
    }
}
