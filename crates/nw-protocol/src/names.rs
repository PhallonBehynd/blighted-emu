// SPDX-License-Identifier: AGPL-3.0-or-later
//! Username, password and character name rules (M2 spec sections 5.1, 5.2 and 3.3 of the game
//! routes). The game client has no character name rule of its own (login JSON note, section 5.4):
//! the rule here is this server's.

/// Shortest username.
pub const USERNAME_MIN_LEN: usize = 3;
/// Longest username.
pub const USERNAME_MAX_LEN: usize = 32;
/// Shortest password, in bytes.
pub const PASSWORD_MIN_BYTES: usize = 8;
/// Longest password, in bytes.
pub const PASSWORD_MAX_BYTES: usize = 128;
/// Shortest character name.
pub const CHARACTER_NAME_MIN_LEN: usize = 3;
/// Longest character name.
pub const CHARACTER_NAME_MAX_LEN: usize = 16;

/// A name or password that breaks a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// Username length or characters.
    #[error(
        "username must be {USERNAME_MIN_LEN} to {USERNAME_MAX_LEN} characters of a-z, 0-9 and _"
    )]
    Username,
    /// Password length.
    #[error("password must be {PASSWORD_MIN_BYTES} to {PASSWORD_MAX_BYTES} bytes")]
    Password,
    /// Character name length or characters.
    #[error(
        "character name must be {CHARACTER_NAME_MIN_LEN} to {CHARACTER_NAME_MAX_LEN} letters and digits, with single spaces, - _ or ' between them"
    )]
    CharacterName,
}

/// The stored form of a username: lower case, checked.
pub fn normalize_username(input: &str) -> Result<String, NameError> {
    let username = input.to_ascii_lowercase();
    let valid_length = (USERNAME_MIN_LEN..=USERNAME_MAX_LEN).contains(&username.len());
    let valid_characters = username
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if valid_length && valid_characters {
        Ok(username)
    } else {
        Err(NameError::Username)
    }
}

/// Checks the password length.
pub fn check_password(password: &str) -> Result<(), NameError> {
    if (PASSWORD_MIN_BYTES..=PASSWORD_MAX_BYTES).contains(&password.len()) {
        Ok(())
    } else {
        Err(NameError::Password)
    }
}

/// The signs a character name may hold, each alone between two letters or digits.
const CHARACTER_NAME_SIGNS: [u8; 4] = [b' ', b'-', b'_', b'\''];

/// Checks a character name: ASCII letters and digits, a letter first, and single
/// [`CHARACTER_NAME_SIGNS`] between them.
pub fn check_character_name(name: &str) -> Result<(), NameError> {
    let valid_length = (CHARACTER_NAME_MIN_LEN..=CHARACTER_NAME_MAX_LEN).contains(&name.len());
    let starts_with_letter = name.starts_with(|first: char| first.is_ascii_alphabetic());
    let valid_parts = name
        .as_bytes()
        .split(|byte| CHARACTER_NAME_SIGNS.contains(byte))
        .all(|part| !part.is_empty() && part.iter().all(u8::is_ascii_alphanumeric));
    if valid_length && starts_with_letter && valid_parts {
        Ok(())
    } else {
        Err(NameError::CharacterName)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_are_lower_cased_and_checked() {
        assert_eq!(normalize_username("Ada_99").as_deref(), Ok("ada_99"));
        assert_eq!(normalize_username("ab"), Err(NameError::Username));
        assert_eq!(normalize_username("a b c"), Err(NameError::Username));
        assert_eq!(normalize_username("ädä"), Err(NameError::Username));
        assert_eq!(
            normalize_username(&"a".repeat(USERNAME_MAX_LEN + 1)),
            Err(NameError::Username)
        );
    }

    #[test]
    fn password_length_is_checked() {
        assert!(check_password("12345678").is_ok());
        assert_eq!(check_password("1234567"), Err(NameError::Password));
        assert_eq!(
            check_password(&"p".repeat(PASSWORD_MAX_BYTES + 1)),
            Err(NameError::Password)
        );
    }

    #[test]
    fn character_names_are_letters_digits_and_single_signs() {
        for name in [
            "Mary Sue",
            "Jean-Luc",
            "Dark_Knight",
            "O'Malley",
            "Ada1",
            "A b-c_d'e",
        ] {
            assert_eq!(check_character_name(name), Ok(()), "{name}");
        }
        for name in [
            " Ada", "Ada ", "-Ada", "Ada_", "Ada  B", "Ada -B", "1Ada", "Ada!", "Ada*", "Ad\u{e4}",
            "Ada\tB", "",
        ] {
            assert_eq!(
                check_character_name(name),
                Err(NameError::CharacterName),
                "{name}"
            );
        }
        assert!(check_character_name("Ada").is_ok());
        assert_eq!(check_character_name("Ad"), Err(NameError::CharacterName));
        assert_eq!(
            check_character_name(&"a".repeat(CHARACTER_NAME_MAX_LEN + 1)),
            Err(NameError::CharacterName)
        );
    }
}
