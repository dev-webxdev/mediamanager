//! Langue des messages envoyés à l'interface (journal, erreurs, progression) : français ou anglais,
//! selon le réglage « Langue de l'application ».
use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

pub fn set(lang: &str) {
    EN.store(lang == "en", Ordering::Relaxed);
}

pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

/// `tr!("Texte {x}", "Text {x}")` : le message dans la langue de l'appli (mêmes arguments que `format!`).
#[macro_export]
macro_rules! tr {
    ($fr:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::en() { format!($en $(, $a)*) } else { format!($fr $(, $a)*) }
    };
}

#[cfg(test)]
mod tests {
    // ne change pas la langue globale : les autres tests tournent en parallèle et attendent le français
    #[test]
    fn french_by_default() {
        let n = 3;
        assert_eq!(tr!("{n} film(s)", "{n} movie(s)"), "3 film(s)");
        assert_eq!(tr!("{} film(s)", "{} movie(s)", n), "3 film(s)");
    }
}
