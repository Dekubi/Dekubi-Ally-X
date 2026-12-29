//! Larp More Better's startup backend names, shared with the launcher.
//! A backend never asks for a multiplier or overrides a named generator.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Auto,
    Streamline,
    Ngx,
    NoProxy,
    Generator(&'static str),
}

impl Request {
    pub fn parse(backend: Option<&str>, generator: Option<&str>) -> Self {
        match backend.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("streamline" | "dlss_streamline" | "sl" | "skodar") => Self::Streamline,
            Some("native" | "ngx" | "dlss_ngx") => Self::Ngx,
            Some("0" | "off" | "no" | "false") => Self::NoProxy,
            _ if generator.is_some_and(|name| !name.trim().is_empty()) => Self::Auto,
            Some("xess") => Self::Generator("xess"),
            Some("fsr") => Self::Generator("fsr"),
            Some("mvfg") => Self::Generator("mvfg"),
            _ => Self::Auto,
        }
    }

    pub fn generator(self) -> Option<&'static str> {
        match self {
            Self::Generator(name) => Some(name),
            _ => None,
        }
    }

    pub fn allows_proxy(self) -> bool {
        matches!(self, Self::Auto | Self::Streamline)
    }
}

#[cfg(test)]
mod tests {
    use super::Request;

    #[test]
    fn explicit_native_is_separate_from_proxy_and_generator_selection() {
        for name in ["ngx", " DLSS_NGX ", "native"] {
            let choice = Request::parse(Some(name), Some("dlss"));
            assert_eq!(choice, Request::Ngx);
            assert!(!choice.allows_proxy());
            assert_eq!(choice.generator(), None);
        }
        for name in [None, Some("default"), Some("auto"), Some("unknown")] {
            assert_eq!(Request::parse(name, None), Request::Auto);
        }
        for name in ["sl", "streamline", "dlss_streamline", "skodar"] {
            assert_eq!(Request::parse(Some(name), None), Request::Streamline);
        }
        assert!(!Request::parse(Some("off"), None).allows_proxy());
        for name in ["xess", "fsr", "mvfg"] {
            assert_eq!(Request::parse(Some(name), None).generator(), Some(name));
            assert_eq!(Request::parse(Some(name), Some("ditto")), Request::Auto);
        }
        assert_eq!(Request::parse(Some("6"), None).generator(), None);
    }
}
