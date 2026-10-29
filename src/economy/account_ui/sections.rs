/// Account pages; every page is reachable without an economic command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountSection {
    #[default]
    Holdings,
    Split,
    Returns,
    Queue,
    Disclosures,
    History,
}

impl AccountSection {
    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Holdings => "Holdings",
            Self::Split => "Today's split",
            Self::Returns => "Returns",
            Self::Queue => "Queue",
            Self::Disclosures => "Disclosures",
            Self::History => "History",
        }
    }

    pub(super) const fn next(self) -> Self {
        match self {
            Self::Holdings => Self::Split,
            Self::Split => Self::Returns,
            Self::Returns => Self::Queue,
            Self::Queue => Self::Disclosures,
            Self::Disclosures => Self::History,
            Self::History => Self::Holdings,
        }
    }

    pub(super) const fn digit(digit: char) -> Option<Self> {
        match digit {
            '1' => Some(Self::Holdings),
            '2' => Some(Self::Split),
            '3' => Some(Self::Returns),
            '4' => Some(Self::Queue),
            '5' => Some(Self::Disclosures),
            '6' => Some(Self::History),
            _ => None,
        }
    }
}
