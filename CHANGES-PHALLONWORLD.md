# PhallonWorld changes

A changed version of Blighted Emu (https://github.com/BlightedEmu/blighted-emu), from commit
1d0f8fcd4a282c55a7418c93341e8afbc219ad36. Changed in December 2026. The licences are unchanged:
AGPL-3.0-or-later (`LICENSE`), and GPL-3.0-or-later for the launcher. The exact changes are
the commits of this branch.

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
- A body whose climb ends inside a rock comes out on its top; the walls that a cannon breaks hold nobody; a shrine hides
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
- The launcher's changed copy of the game puts skins on daggers and opens the dye screen for a worn weapon (`patch_client.rs`).
