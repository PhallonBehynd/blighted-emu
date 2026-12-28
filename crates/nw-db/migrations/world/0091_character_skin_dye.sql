-- SPDX-License-Identifier: AGPL-3.0-or-later
-- The dye a character gave each skin (retail inventory service `EquippedSkins`: one entry per
-- skin, owned by the character, with the members r, g, b, a). It stays when the skin comes off
-- an item, and the skin has it again on whatever item it goes next. Only sim writes this table.

CREATE TABLE character_skin_dye (
    character_id UUID NOT NULL REFERENCES player_character (character_id) ON DELETE CASCADE,
    -- The CRC-32 of the lowercase appearance id, the skin's id on the wire.
    appearance BIGINT NOT NULL CHECK (appearance >= 0 AND appearance <= 4294967295),
    -- The four DyeColorData indexes of its dye channels (R, G, B, A), 0 for none.
    dye SMALLINT[] NOT NULL CHECK (cardinality(dye) = 4),
    PRIMARY KEY (character_id, appearance)
);
