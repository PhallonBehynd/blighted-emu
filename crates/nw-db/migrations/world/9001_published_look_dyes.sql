-- PhallonWorld: the published look may also hold the dye of each of its five slots, so the
-- character screen shows them (five items, or five items and five dyes). The number is high so
-- that it never meets one of BlightedEmu's.
ALTER TABLE player_character
    DROP CONSTRAINT player_character_published_look_check,
    ADD CONSTRAINT player_character_published_look_check
        CHECK (cardinality(published_look) IN (5, 10));
