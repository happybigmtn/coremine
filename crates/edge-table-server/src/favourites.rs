//! Favourites (spec "Statistics and favourites", grill log Q25 and Q118): up to
//! [`LIMIT`] saved books per identity, kept by the identity's session on the Table Server
//! rather than in a browser, so the page and the identity's agent see the same list. Each
//! carries what the drawer shows (its chip count, the numbers it covers and its amount) and
//! its book by roster target ID, which `place_favourite` puts on the felt in one edit.
//!
//! IDs are `f1`, `f2`, … in order of saving and never reused within a session, so a replayed
//! transcript names the same favourites.
use crate::protocol::{PublicBook, Refusal};
use serde::Serialize;

/// The most favourites an identity keeps.
pub const LIMIT: usize = 30;

/// The longest name a favourite may have, in characters.
pub const NAME_LIMIT: usize = 40;

/// One saved book.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Favourite {
    pub id: String,
    pub name: String,
    pub game: String,
    pub book: PublicBook,
    /// The fewest of the table's chips that make up the book.
    pub chips: u32,
    /// The numbers the book covers, in the game's printed order.
    pub numbers: Vec<String>,
    /// The book's total stake, in atomic units.
    pub amount: i64,
}

/// What a game says about a book for its favourite: its chip count and covered numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BookFacts {
    pub chips: u32,
    pub numbers: Vec<String>,
}

/// One identity's favourites.
#[derive(Clone, Debug, Default)]
pub struct Favourites {
    saved: Vec<Favourite>,
    saves: u64,
}

fn unknown(id: &str) -> Refusal {
    Refusal::new(
        "unknown_favourite",
        format!("No favourite {id}; list them with favourites"),
        None,
    )
}

impl Favourites {
    /// Every favourite, oldest first.
    #[must_use]
    pub fn list(&self) -> &[Favourite] {
        &self.saved
    }

    /// The name the next save takes when it is given none: numbered by saves, as IDs are,
    /// so a deleted favourite's number is not used again.
    #[must_use]
    pub fn next_name(&self) -> String {
        format!("Favourite {}", self.saves + 1)
    }

    /// The favourite `id`.
    ///
    /// # Errors
    /// `unknown_favourite`.
    pub fn get(&self, id: &str) -> Result<&Favourite, Refusal> {
        self.saved
            .iter()
            .find(|favourite| favourite.id == id)
            .ok_or_else(|| unknown(id))
    }

    /// Saves `book` of `game` under `name` (absent: `Favourite n`).
    ///
    /// # Errors
    /// `favourite_name` for an empty or overlong name, `empty_book`, `favourite_exists` for a
    /// book already saved, and `favourites_full` at [`LIMIT`].
    pub fn save(
        &mut self,
        name: Option<&str>,
        game: &str,
        book: PublicBook,
        facts: BookFacts,
    ) -> Result<&Favourite, Refusal> {
        let name = name.map(str::trim);
        if let Some(name) = name {
            if name.is_empty() || name.chars().count() > NAME_LIMIT {
                return Err(Refusal::new(
                    "favourite_name",
                    format!("A favourite's name is 1 to {NAME_LIMIT} characters"),
                    i64::try_from(NAME_LIMIT).ok(),
                ));
            }
        }
        if book.is_empty() {
            return Err(Refusal::new("empty_book", "Place a bet first", None));
        }
        if let Some(saved) = self
            .saved
            .iter()
            .find(|favourite| favourite.game == game && favourite.book == book)
        {
            return Err(Refusal::new(
                "favourite_exists",
                format!(
                    "This book is already saved as {} ({})",
                    saved.name, saved.id
                ),
                None,
            ));
        }
        if self.saved.len() >= LIMIT {
            return Err(Refusal::new(
                "favourites_full",
                format!("Favourites hold {LIMIT} books; delete one to save another"),
                i64::try_from(LIMIT).ok(),
            ));
        }
        let name = name.map_or_else(|| self.next_name(), str::to_owned);
        self.saves += 1;
        let id = format!("f{}", self.saves);
        let favourite = Favourite {
            name,
            game: game.to_owned(),
            amount: book.values().sum(),
            book,
            chips: facts.chips,
            numbers: facts.numbers,
            id,
        };
        self.saved.push(favourite);
        Ok(&self.saved[self.saved.len() - 1])
    }

    /// Deletes the favourite `id`.
    ///
    /// # Errors
    /// `unknown_favourite`.
    pub fn delete(&mut self, id: &str) -> Result<Favourite, Refusal> {
        let index = self
            .saved
            .iter()
            .position(|favourite| favourite.id == id)
            .ok_or_else(|| unknown(id))?;
        Ok(self.saved.remove(index))
    }
}
