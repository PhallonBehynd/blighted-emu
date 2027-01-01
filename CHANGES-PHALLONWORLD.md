# PhallonWorld changes

A changed version of Blighted Emu (https://github.com/BlightedEmu/blighted-emu), from commit
bbb25cd1. Changed in December 2026. The licences are unchanged:
AGPL-3.0-or-later (`LICENSE`), and GPL-3.0-or-later for the launcher. The exact changes are in
`phallonworld.patch`.

- Region goals: three PvP faction missions and a War Board take a region; duels settle contests.
- Town crafting stations show their buildings and work; town project, inn and quest fixes.
- Without a tutorial level, a new character wears its class weapons and starts the main story.
- Expeditions can be entered by a small party; damage dealt and taken follows the party size.
- A market merchant at the trading post: daily gathered materials, and crafted items bought at a
  price of their tier and the crafter's level (`config/market.toml`).
- Turkeys, elk and other prey run away again; house plots show in the towns and can be bought.
- A lone player goes into its expedition on Enter; an owned house shows its options; every character
  has the trading post; area skills show their effects; `!shrines` charts every shrine.
- Entering, leaving and recalling to an own house moves the player to the house's own places; its
  chests open the settlement's storage; the owned houses go out again after a login.
- A game pad's stick near its rest neither moves the body nor cancels a fast travel.
- Expedition pits kill for good; an unstuck no longer loops a death; several expeditions start at
  once; the party size counts once in expedition damage.
- World boss events: one boss a week, one place at a time, scaled by the high level players near it,
  rewards by each player's share of damage and healing (`world_bosses.rs`, `[combat.world_bosses]`);
  the main menu names the week's boss and its loot (`boss_week.rs`).
- Rebuilt data for missing enemies, event objects and war forts; expedition gates open for a lone
  player's plates, seals and pylons (`tools/` holds the scripts that make these files).
- Crafting takes from every storage chest of the player what the bag lacks.
- Expeditions: the level script's loot chests stand and give each player loot; bridges and doors take the timelines and the
  passable state that their own slices name; doors with an azoth seal open with the staff; a player on a pressure plate uses it
  (one plate draws out Amrine's light bridge); the game mode entity, and so the task list, reaches every player of the instance.
- The mount dash reads the game's own dash key, not the dodge key; jumps, dashes and pull-backs are logged.
- A rider faces the way its mount runs (own state and others); a mount food's press runs the game's feeding action; rides are logged.
- Azoth recipe costs are taken from the azoth balance; early stopped harvests are logged with their cause.
- Harvests: a body always has room for the size it has; each input record starts and ends its own interaction; a plant's or
  animal's id that ends in 0 or 1 names the same one. The station fee takes the territory standing's discount.
- Gaps: a vault that ends over a gap that holds a body puts it on the nearest free floor; a body held on every side goes
  back to where it last walked after a second of a held key, jumps included; a vault's obstacle is read on the level's own floors.
- Fishing: the server knows each state of a cast (cast, bite, reel, catch, miss) and plays its step of the client's list.
- Harvests: a gather that the client gives up within 250 ms of its start goes on while the player stays within 1 m.
  An attack ends it only while the attack still plays.
- Gear sets: ten free sets from level 25; a switch brings back the attribute points saved with the set.
- Fishing: a fragment case plays again when its fishing state is entered again.
- Quests: each variant of a gatherable that a quest counts is its own step; an opened chest is locked under both its ids.
- Quest events: level script detectors and spawns stand where the slices put them, encounter roots, quest volumes and
  dungeon entrances are complete, so the main story, tower bosses and season stories can be finished.
- Tools that rebuild missing content files from the game (`bins/content-tool/src/bin`).
- Sign-up can ask for an invitation code; players on the server's own PC get a local address.
- Walls stop a mob's sight, its swings and its shots; a fence or a rock one can look over does not.
- Gear sets take a single weapon, tool or consumable (message 5579 carries the paperdoll slot and a list of loadouts).
- An emptied hidden paperdoll slot (consumables, tools, jewellery) stays in the list with an empty record.
- The friend list and player data answers carry the online state, unless the player hides it.
- Items of a gear set are in the set, not in the bag; one is taken out by its key, whatever slot the client names.
- Turning quest objects (cyclic gatherables) are announced with their script component and each player's state.
- `!queststep <objective> [player]` ends the event steps a player waits at.
- The trading post lists and sells the items of every storage chest; the merchant also buys unbound loot and pays by rarity
  (`[loot]` and `[rarity]` in `config/market.toml`).
- Expedition exit stones appear with the last boss's death; a boss intro ends with its own clip; a stack out of a gear set joins the bag's.
- Expedition chests send the objects their slice spawns to be seen (`Gate::parts`) and their open and locked interact states; a body of collision type 0 takes its mesh's shape, not a left-over query box (light bridge); an encounter can wait for the use of an object (`USE_STARTS`, Amrine's foreman).
- `[combat] expedition_wait = false`: entering an expedition or a trial starts no wait for the next one; `!forgive [player]` ends a saved one.
- The launcher can be built with a server, a version, a news feed and its own updates filled in. It has
  the PhallonWorld look and names (`PhallonWorldLauncher`, `PhallonWorld.exe`), and takes over the
  settings and the game copy of an earlier version.
- Linux: `bins/launcher/linux` has the installer; the launcher finds the certificate files of Fedora and openSUSE too.
- A fight is not left beside its enemy, stones turn by standing near them, running enemies step around bodies, enemies
  without a model show a relative's.
- A body whose climb ends inside a rock comes out on its top; a shrine hides
  its visitors from enemies; furniture is placed from the storage; a login inside an own house keeps its door working;
  event azoth is paid; a mission's containers count in its expedition only; a fishing action the client dropped ends.
- Combat: a perk that names several abilities turns on each; a worn perk's gear score scales its own numbers; abilities that a
  player's effects equip fire; standing duration changes (`StandingDuration`); more passive conditions (actions, grit, crowds, hit
  counts, all on cooldown) and effects; an ability strike holds the grit of its own fragment.
- Status effects and consumables give mana (`Mana`, `ManaRate`) and heals by base health (`HealthModifierBasePercent`); health
  floors (`HealthMin`) and abilities that survive a fatal hit; shots that pass through a friend fire the shooter's abilities;
  `ManaCostMult`; standing group auras; abilities by time in an action and by an early block.
- Music: the performer's state, instrument and rank answer the action's conditions, so a performance keeps its action running.
- Climbing: ledges of more heights can be climbed, and steps up are smoother; feeding a mount runs its feeding action.
- Collision import: a wall that names an outline takes that outline, not the default box beside it.
- Bulk moves know the item classes of charms and cut gems; the Gawain trial's side doors open at the boss's fall; the ice castle
  opens at the end of Daichi Saito's quest.
- Artifact effects are perk charms (`content/`, `ACharm_*`): an artifact that would drop or be given becomes its charms, the
  artifact quests do not start; the launcher puts the client's part of them into the game while it runs (`charm_pack.rs`).
- Worn perks: health, stamina, armor, potion and cooldown effects count; a bleed, burn or poison from a perk does its damage;
  charms add up per piece of gear up to the row's limit; Consume and effects moved to a target work.
- Enemies in the open world notice players at the range of their own level data. `!unlock` and `!lock` set an achievement.
- The Reekwater shop sells a box of ten perk charms and a cache with one artifact charm; perk charms weigh nothing.
- A player respawns at a town it has been in, or at its inn, from any distance.
- Many boxes of one stack can be opened at once; the rest stay closed when the bag is full.
- New design file kinds: ability, perk bucket, resource, recipe.
- A locked shot or swing goes to the locked target, wherever the camera looks. Nests keep their enemies standing (`mobs/nests.rs`).
- Expedition chests without a rule stand open; Amrine's follow their fights; its bridge plate waits for the orb and the vestibule.
- A boss is invulnerable until its own intro event; an encounter's start ends a task only with a player near it; the task list goes
  out a few seconds after the entry; a boss's name plate is no longer kept on the screen (`UIFeatures`).
- An accepted duel of two players is fought as a 1v1 arena match (`bins/sim/src/world/duel_arena.rs`, `QueueCall::Duel` and `DuelWon` in
  `crates/nw-bus`, `matchmaking.rs` of the director); a match of two starts early when both are ready and bars no queue; the winner decides a
  region contest; the arena queue is 1v1 and a group bigger than a team queues one by one.
- Daggers: the six skills with their repeats for combo points, Stealth, drops beside the rapier of each tier, recipes of tier 1 to 5.
- Every shot of a skill fires (`BasicAttack::later_shots`: Rapid Shot, the fourth dagger throw). A silent client's drop is logged, and
  a frame is sent again for about ten seconds before the connection ends.
- Item numbers as the client counts them: rows the game excludes take none, our own items take the place of a spare one.
- Fishing holds the pole's `Tool` mark, so its actions run; a music performance goes on after its key; quest pins are kept.
- A trial's boss that falls before its kill stage ends the fight; a cutscene stage that is over counts for the quests; the Heartforge wall opens healthy.
- A taken fort or tower locks for an hour and is then free for all; a faction with the fort and all towers of a territory keeps them
  until another takes them or the daily reset; towers are open outside the race window. A PvP mission turns the PvP flag on and holds it.
- The forts have their closed gates in the open world: only players flagged for PvP get in, everyone gets out.
- Trade messages go to the trade component on the player's social child; unstuck and distance end a trade. Runeglass gems fit gem sockets;
  a repeated charm request is ignored.
- Recipes with `SkipGrantItems` give no item. Reekwater chests give soulmarks. Any faction vendor takes a finished faction quest.
- Transmog: the player state says that the looks are ready and owns every armour and weapon look.
- An arena match uses the level's own game mode entity (its capital's id and the instance's phase), so the match screen gets
  its data; a match of two starts 20 seconds after both have loaded in.
- The town project board takes an earned region too.
- A town project start replaces the running project of its type, as the client's "replace" question says.
- The end of an arena match and a duel gives the game's PvP experience, azoth salt and arena cache; the PvP experience has its rank table.
- A recovery code gets a player back into an account in the launcher (global migration 0014, `password_recovery.rs`).
- A downed player gives up with the game's own key; a player's loot bags stay its own after a new login; the musket's heavy shots and
  the bow's Penetrating Shot go through bodies (`PIERCING_ATTACKS` in `projectile.rs`); empty charm sockets of one kind can repeat.
- A perk charm takes the place of a charm of its own socket type; an upgrade or repair of a worn item reads
  its paperdoll slot; gem setting pins give a craft a second gem socket.
- Joined with BlightedEmu bbb25cd1 (December 28, 2026); enemy stuns are shorter for a small expedition party.
- The Den of Mirrors opens to a player who stands still beside its bookcase or a mirror (`mirror_room.rs`); a craft that makes
  nothing still announces the change of its materials.
- The way out of the Old Warrior's trial is open for five minutes; a bag above its limit slows the player by its weight, to 30% at
  the least; the whole way up to a mirror counts, and the Moonscale Door lets a player back in.
- Loot tables with a bias lean to the weapon kinds and armor weights that the player wears; a gear set keeps the weapon masteries
  of its weapons; the PvP track sells perk charms in place of artifacts (`ARTIFACT_CHARMS`); fishing hotspots are found by their
  own number, run empty after 30, 20 or 10 fish and come back; a thrown dagger looks like one; bait from every second flint.
- An owned house is found again by its place when its plot card has a new id (`rebind_homes`).
- The enemies of a world boss event notice players by their own senses; heartbeats and inputs of a gateway count under load.
- The world boss events of Ebonscale Reach stand at another place (`MOVED_SITES`).
- Experience earned while flagged for PvP pays azoth salt (`give_flagged_salt`).
- Past level 70 the other players are sent the veteran level (`veteran_level_of`), which the launcher's changed copy of the name plate shows in a laurel.
- Veteran levels pay gold, umbral shards and charm caches once each, and give luck, damage and titles (`world/veteran.rs`, `VETERAN_TITLES`).
- A list of enemy families with plus signs between is read too (Ultimate Combat Trophy).
- The player's own game is told its veteran level in an unused progression (`SHOWN_LEVEL`), and menus and player cards get the level with the veteran levels on top (`listed_level_of`); the launcher's changed copies of four game scripts show it in a laurel.
- A catch gives fishing experience by the tier of the worn pole (`pole_experience_scale`).
- Later BlightedEmu fixes: house plot doors, walls and enter screen, bait window, trial timer, staff coins.
- Three fixes of the fork RinesThaix: fishing task counts, pending rewards, title unlocks.
- The launcher's changed copy of the game puts skins on daggers and opens the dye screen for a worn weapon (`patch_client.rs`).
- Player reports of 2026-12-29: a login inside an expedition keeps the quests' game mode; tombs of
  Brimstone give their offerings through a shut lid; a charm goes into an empty slot of its kind
  first; a fight whose start another quest step skipped still begins; riders show their mounts to
  others again; standing beside an arcane well of the Starstone Barrows uses it; an invite inside the
  own group shows the group again.
- A charm goes into exactly the slot the player selected. A charm it overwrites comes back by a chance
  of 50 %; else the player gets materials of its recipe: the seal or matrix by a chance of 50 %, and
  up to 95 % of each other material.
- The merchant sells every gathered material of the recipes, priced by the time it takes to gather it, and
  buys them back at `[gathered] buy_share` of that price; an item of `[crafted.item_value]` has one price
  for every crafting level and rarity: its materials, both trading taxes and 10 % (`config/market.toml`).
- Territory standing cards of trading tax, gathering speed and standing gain work in their territory:
  5 % for the first, 0.9 of the one before for each later one (`standing_bonus_share`).
- The property tax standing card lowers the weekly tax of a house in its territory by the same shares.
- Dyes in a storage are no longer sent to the client as usable dyes.
- Less work per tick: boss phases only for events with such a mob; a freed or kept fort or tower is stored.
- A normal expedition or raid holds the loot tags of its game mode, as a mutated one did: its own gear and materials drop.
- The table of a game event's item reward is rolled with the event's loot tags; the Hive of Gorgons pays at its last boss.
- The launcher has a button for the community's item database (`NW_LAUNCHER_BUILT_IN_DATABASE`). It opens the page signed in: the page's sign-in service gives a code for the launcher login (`signed_in_page`).
- The launcher's changed copy of the game has a minimap beside the compass, with rows in the settings and a place in the HUD editor.
- The last rank of each faction armory sells the arcana cards The Hermit and Echo in place of two gypsum orbs; the third orb offer gives three.
- Every tick: dead bodies, encounter roots, object solids, timed slices, the boss rotation and worn perks are read only where
  something changed. The live program is built for x86-64-v3 with whole-program optimisation and a measured profile.
- The Well of Fortune sells the charms of its two artifacts, as often as a player likes; at most 50 containers of a stack open at once.
- A charm goes into the slot the player sees: the client orders an item's perks by itself. A charm can be taken out.
- Group states carry "no dungeon", so that a grouped player can enter an expedition alone; the entry screen reads the player's own state.
- An object of a trial that a later quest step takes refuses the player until that step; an area trigger of an expedition reports to the quest of each player in it.
- The part of a hit that a gem converts shows as its own number. Every offer list of a player trade has a new version.
- Town missions taken before the community goals existed count as town missions again; a town that offers a mission the player already has says so.
- A mob takes an aimed shot only with no wall or floor before its target, `VisibilityRaycast` asks the level's solids, and a call to the group does not go through a floor (`share_aggro`).
- A pass through a teleport door ends the `TaskInteract` step that asks for the door (`Quest_02790`).
- The castle Syleio Seko uses its refresh config's own times instead of the measured rule (`FILE_TIME_PLACES`).
- Every open-world enemy stays away at least `enemy_respawn_least_ms` (5 min) after its death; named monsters with unique named gear (`named_droppers.txt`) come back after `named_respawn_ms` (90 s). Scripted fights keep their times.
- Groups, group finder lobbies and raid groups get an id of the dynamic form (`new_entity_id`): the id had bit 0 of its first byte set in half of all groups, the client took such a group for a level object, and it had no group list, no marks on the compass and none on the map.
- An instanced chest takes several openers at once (`Nodes::open_own`).
- A kill credits every member of a credited player's group in the credit range (`with_groups` in `kill_rewards.rs`); achievements and seasons count it for each credited player.
- The leviathan trial (QuestNihilo) leaves its first stage: start_intro_check is an area trigger of 35 m, which a player who comes near ends (dungeon_script.rs).
- Enemies whose spawn is in Reekwater see and hear players, and call their group, at half their usual distances (`CALM_TERRITORIES`).
- Other players see a rider's mount for the whole ride: bit 0 of `mountRemoteFlags` says that the player is mounted, not that it dashes.
- A player who falls through a known gap between two rocks of the open world is put back on the surface (`GROUND_GAPS`).
- The trading post lists every storage of a player: the client's one-town storage limit no longer stops an order; refused orders are logged.
- The inputs of all players run side by side: they wait until every player has one, at most until a few milliseconds before the next tick (`input_gather.rs`); an input reads the bag weight share of the last tick instead of working it out again.
- A player who logs in again within a minute of its logout keeps the raw id that the others' cards name, so they can revive it (`end_lingering`); a downed or dead player drinks no potion.
- The storage standing cards raise the weight limit of the storages of their territory by 25 each (`storage_bonus_weight`, sent as the container's bonus).
- Furniture can be salvaged, alone and by class with its own rarity: a fifth of its recipe, or its coins.
- Storage chests in a house raise the weight limit of its town's storage by their `StorageBonus`, as many as the house type lets count.
- The upkeep of a territory is paid from the wallet the client names (2738's flag: the company treasury, else the payer's own).
- A paid town project runs on until it has its points, as long as its company owns the territory (`RUN_ON_MS`).
- A mob killed whole by one hit shows its first damage 100 ms before its death.
- An order is completed at an open trading post only; a house is entered within 60 m of its door; the least respawn time holds in the open world only; a downed player uses no item from its bag.
- Achievements count faction missions, crafts, repairs, camps, emotes, revives, duels, arena wins, control points, supplies, group kills, played time, charted places, settlements, lore pages, houses and the best gear score.
- Trials: the encounter waits for a client that still loads, asks the clients for its cutscenes (6969) and goes on without one that no client starts; a beaten boss does not come back.
- Achievements count the fish caught, the hooked fish that got away and the length and weight of the fish caught (`TrueFalse` tells the two measures of a row apart).
- The trees and boulders that a region places in groups (a distribution slice of spawners) are gatherable points of the world file; they come after all others, so saved harvests keep their point numbers (`group_points`).
- The place and id of a locked target are read from the right field of the input record (BlightedEmu 96a7890a): ground spells and heals with a target lock.
- Each pick of a craft request fills its own recipe slot, and what one slot takes is not counted for the next (BlightedEmu 9b583540, 64cc06c3); the empty pick of an azoth slot is left out, also where it stands before another slot.
- A craft counts and takes the stacks of the quick slots too, after the bag and the storages, as the client's crafting list does (`take_quick`).
- A launcher session lasts 7 days (`game_session_ttl_seconds`): the client renews its login before the end of a session and stopped there after 115 minutes.
- A finished quest whose task tree holds a container twice (`99E_MSQ_10_ToCaerDun`) is turned in by the talk with its NPC:
  the client never sends that turn-in.
- The merchant pays for charms by their recipes; `[crafted.per_day]` gives items their own daily quantity by name (`config/market.toml`).
- The launcher's changed copy of the game: the minimap has a zoom, shows the lore notes the player has not read, and can hide lore
  notes, animals, ore and plants; the lore table holds the place of each open-world note.
- The season track gives its rewards to everyone: every account holds the premium track; Marks of Fortune in a reward are Artifact Charm
  Caches (500 are one, 1,000 are two) and an artifact is the charm with its perk (`MARKS_PER_CACHE`, `charms_for_artifacts`).
- The season counts what it never counted: refining, crafting, gathering, salvaging, elite and named kills, expeditions, duels, arenas and control points.
- Season experience past level 100 earns season boosts, one for each 2,750: the player chooses combat, gathering, crafting or luck
  (`season_boosts.rs`); the client's changed scripts show the cards and the totals of all bonuses.
- A player who logs in beside the own house stays in the street: only a login inside it goes to the house.
