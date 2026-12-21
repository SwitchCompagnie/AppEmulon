# Tested games

This list shows every game tested with AppEmulon so far, and how far each one gets.

Each game was tested with the version shown. Another version of the same game may behave differently, so use that one if you can.

**Score** (out of 10): 10 perfect, the whole game plays at full speed with sound · 8–9 playable, minor issues ·
6–7 playable with noticeable issues (slow, glitches) · 4–5 reaches gameplay but hard to play · 3 menus only ·
2 title screen or intro only · 1 starts then stops (online-only or blocked) · 0 does not start.

The table below is generated from [`compat/games.toml`](compat/games.toml) by `appemulon compat scan`, which starts
every game it has an IPA for. **Checked** says whether a person rated the game (by hand) or the scan did (auto: never
more than 3, since it cannot play). The scan lets a game go on past functions and methods AppEmulon does not provide,
and takes 1 point off a game that calls 1 to 3 of them, 2 points if it calls more (never below 1 once the game draws).
**Not implemented** counts what the game imports or calls that AppEmulon does
not provide yet: functions, constants, and methods. A method shows as `-[Class method]` (or `+[Class method]`) when
the game uses an iOS class that declares it and AppEmulon provides it neither on that class nor on any other iOS class
that declares it, and as `@selector(method)` when no AppEmulon class answers a method that an iOS framework the game
links declares. Methods the game implements itself, or that its properties and Core Data models provide, are left
out; the method count is approximate.

| Game | Version tested | Score | Status | Checked | Not implemented |
| --- | --- | --- | --- | --- | --- |
| TETRIS | 1.1.10 | 9/10 | Plays smoothly | by hand |  |
| Paper Toss 2 | 1.2.2 | 9/10 | Plays smoothly | by hand |  |
| Zuma's Revenge HD (iPad) | 1.1 | 8/10 | Playable | by hand |  |
| Need for Speed Undercover | 1.2.5 | 8/10 | Playable | by hand |  |
| Candy Crush Saga | 1.0 | 8/10 | Playable | by hand |  |
| Zombie Lane | 1.2.7 | 8/10 | Playable | by hand |  |
| Cartoon Wars | 1.0.3 | 8/10 | Playable | by hand |  |
| Minecraft – Pocket Edition | 0.1.2 | 8/10 | Playable | by hand |  |
| Bomberman Touch | 2.5 | 8/10 | Playable | by hand |  |
| Arkanoid | 1.0 | 8/10 | Playable | by hand |  |
| Nyan Cat Adventure | 1.0 | 8/10 | Playable | by hand |  |
| Temple Run | 1.5 | 8/10 | Playable | by hand |  |
| Mega Run | 1.6.1 | 8/10 | Playable | by hand |  |
| Rabbids Go Phone Again | 1.1.5 | 8/10 | Playable, the photo mode uses the PC webcam | by hand |  |
| Crafted | 1.0.2 | 8/10 | Playable (first start takes about 20 seconds) | by hand |  |
| Asphalt 5 | 1.1.0 | 8/10 | Playable | by hand |  |
| Doodle Jump (free) | 1.0 | 8/10 | Playable (hold ← or → to tilt) | by hand |  |
| Fruit Ninja HD (iPad) | 1.8.2 | 8/10 | Playable | by hand |  |
| Angry Birds Rio HD (iPad) | 1.4.3 | 8/10 | Playable | by hand |  |
| Tower Bloxx: New York | 1.0.2 | 8/10 | Playable | by hand |  |
| Angry Birds HD Free (iPad) | 1.0.0 | 8/10 | Playable | by hand |  |
| Chuck Norris: Bring On the Pain! | 1.0.9 | 8/10 | Playable | by hand |  |
| TRON: Legacy | 1.31 | 8/10 | Playable | by hand |  |
| Jetpack Joyride | 1.6.2 | 8/10 | Playable (first start takes about 25 seconds) | by hand |  |
| Cooking Mama | 2.0.0 | 8/10 | Playable | by hand |  |
| Bejeweled Blitz | 1.11.0 | 7/10 | Playable, a bit slow | by hand |  |
| Cut the Rope Original™ | 2.5 | 7/10 | Playable; slide the age wheel, then tap OK | by hand | 16: `-[NSArray indexOfObjectWithOptions:passingTest:]`, `-[NSManagedObject didChange:valuesAtIndexes:forKey:]`, … |
| Cut the Rope HD | 2.5 | 7/10 | Playable; slide the age wheel, then tap OK | by hand | 16: `-[NSArray indexOfObjectWithOptions:passingTest:]`, `-[NSManagedObject didChange:valuesAtIndexes:forKey:]`, … |
| Penumbear | 1.2 | 6/10 | Intro and first level play; Brag mode stays off because Kamcord needs iOS 5 | by hand | 8: `-[AVMutableComposition insertEmptyTimeRange:]`, `_CGImageSourceCreateIncremental`, … |
| Michael Jackson: The Experience HD | 1.0.3 | 5/10 | Reaches the dance gameplay; controls not tested | by hand |  |
| Ninja (Ketchapp) | 1.1.1 | 4/10 | Reaches gameplay | by hand |  |
| Tekken Bowl | 1.0.2 | 4/10 | Reaches gameplay | by hand |  |
| Alert Meteor 2 | 1.3 | 4/10 | Reaches gameplay | by hand |  |
| The Simpsons Arcade | 1.1.43 | 4/10 | Reaches gameplay | by hand |  |
| Despicable Me: Minion Mania | 1.1.0 | 4/10 | Reaches the first level | by hand |  |
| Geometry Dash Meltdown | 1.00 | 4/10 | Reaches gameplay (plays the first level after Everyplay's "build has expired" alert) | by hand |  |
| Chuzzle | 1.0 | 4/10 | Reaches the How to Play screen; gameplay not tested | by hand |  |
| Zombie Carnaval | 1.0.0 | 3/10 | Reaches the main menu | by hand |  |
| The Karate Kid | 2.0 | 3/10 | Reaches the main menu | by hand |  |
| Minecraft – Pocket Edition Lite | 0.1.2 | 3/10 | Reaches the main menu | by hand |  |
| Beyond: Touch | 1.04 | 3/10 | Reaches the main menu | by hand |  |
| Tentacles: Enter the Dolphin | 1.1 | 3/10 | Reaches the main menu | by hand | 1: `-[ADBannerView adSpace]` |
| Geometry Dash Lite | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Alpine Racer | 1.0.0 | 3/10 | Reaches the character selection | by hand |  |
| Sky Gamblers: Air Supremacy | 1.0.1 | 3/10 | Reaches the main menu | by hand |  |
| SpongeBob Kart | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| The Sims 3 | 1.0.84 | 3/10 | Reaches the main menu | by hand |  |
| Bejeweled 2 | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Super Hockey | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Candy Ninja 2 | 1.1 | 3/10 | Reaches the main menu | by hand |  |
| SAS: Zombie Assault 3 | 2.025 | 3/10 | Reaches the loadout menu | by hand | 1: `@selector(id)` |
| Jumping Knights | 1.2.0 | 3/10 | Reaches the main menu | by hand |  |
| Transformers: Dark of the Moon HD (iPad) | 1.0.0 | 3/10 | Reaches the main menu | by hand |  |
| Reckless Racing 2 | 1.0.7 | 3/10 | Reaches the profile menu | by hand |  |
| Trainz Driver | 1.1.4.1 | 3/10 | Reaches the main menu | by hand |  |
| Bomberman Touch 2: Volcano Party | 2.0 | 3/10 | Reaches the main menu | by hand |  |
| BMW Sauber F1 Team Racing 09 | 1.0.2 | 3/10 | Reaches the title menu | by hand |  |
| contr2BrothersSupper (IceFish) | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Back to the Future: The Game (iPad) | 1.4.20 | 3/10 | Reaches the episode menu (the Play button shows in Russian) | by hand |  |
| MotoHeroz | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| SAS: Zombie Assault TD | 1.3 | 3/10 | Reaches the main menu | by hand |  |
| Fast & Furious Adrenaline | 1.0.0 | 3/10 | Reaches the race selection | by hand |  |
| Cube Run II | 1.0 | 3/10 | Reaches the menu | by hand |  |
| Glow Hockey | 2.2.4 | 3/10 | Reaches the menu (use the turn button on the left to hold it upright) | by hand |  |
| Galaxy Life: Pocket Adventures (iOS 4 version) | 1.2.7 | 3/10 | Reaches the main menu and options | by hand |  |
| Monsters Run | 1.3.1 | 3/10 | Main menu | by hand |  |
| SpongeBob Bikini Bottom Sports | 1.0 | 3/10 | Main menu | by hand |  |
| Kinectimals | 1.1 | 3/10 | Main menu | by hand |  |
| Hungry Shark Evolution | 1.0.1 | 3/10 | Main menu | by hand | 2: `-[ADBannerView adSpace]`, `-[ADInterstitialAd adSpace]` |
| LEGO 4+ | 1.0 | 3/10 | Main menu | by hand |  |
| Lost Oddies | 1.0.3 | 3/10 | Main menu | by hand |  |
| The Dark Knight Rises | 1.0.0 | 3/10 | Main menu (first loading takes about a minute and a half) | by hand |  |
| Battlefield: Bad Company 2 (iPad) | 1.0.2 | 3/10 | Main menu | by hand |  |
| RollerCoaster Tycoon Classic | 1.1.4 | 3/10 | Main menu and expansion shop; slow (about 5 fps) | by hand | 1: `@selector(valueForAttribute:)` |
| Voltron: Defender of the Universe | 1.0 | 3/10 | Main menu | by hand |  |
| Playhouse | 1.2.0 | 3/10 | Reaches its title or menus | by hand | 4: `@selector(attributes)`, `@selector(isForMainFrame)`, … |
| Micro Machines | 1.0.0 | 3/10 | Reaches its title or menus | by hand | 1: `@selector(valueForAttribute:)` |
| RoboCop™ | 1.0.2 | 3/10 | Reaches its title or menus | by hand | 1: `@selector(valueForAttribute:)` |
| Death Dome | 0.3.0 | 3/10 | Reaches its title or menus | auto | 1: `@selector(valueForAttribute:)` |
| iZombieland | 1.4.9 | 3/10 | Reaches its title or menus | auto | 1: `@selector(imageWithSize:)` |
| 007 Pack | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| 1 vs 100 | 1.1.1 | 3/10 | Reaches its title or menus | auto |  |
| Asphalt 9: Legends | 0.2.9 | 3/10 | Reaches its title or menus | auto | 9: `-[UIView didAddSubview:]`, `@selector(index)`, … |
| Vector for iPhone | 1.0.3 | 3/10 | Reaches its title or menus | auto |  |
| Story Game | 1.4 | 3/10 | Reaches its title or menus | auto |  |
| Bongo Touch | 1.12 | 3/10 | Reaches its title or menus | auto |  |
| Call of Duty: Black Ops Zombies 1.0.0 | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Call of Duty | 1.4.1 | 3/10 | Reaches its title or menus | auto | 4: `-[NSManagedObject didAccessValueForKey:]`, `-[NSManagedObject didChangeValueForKey:withSetMutation:usingObjects:]`, … |
| Circus Atari | 1.4.0 | 3/10 | Reaches its title or menus | auto |  |
| Victory Day | 1.2.7 | 3/10 | Reaches its title or menus | auto |  |
| Men in Black 3 | 1.0.0 | 3/10 | Reaches its title or menus | auto | 2: `-[ADBannerView adSpace]`, `-[ADInterstitialAd adSpace]` |
| James Bond: World of Espionage | 0.1.0 | 3/10 | Reaches its title or menus | auto |  |
| Transformers: Alliance 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Transformers: Alliance 3 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Transformers: Defiance 1 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| StormBorn | 4.39.109 | 3/10 | Reaches its title or menus | auto | 5: `-[UIWindow setLevel:]`, `@selector(depth)`, … |
| Galaxy Squad | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Ava's Quest | 1.2 | 3/10 | Reaches its title or menus | auto |  |
| FINAL FANTASY AGITO | 15.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Call of Mini™ Zombies 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Rabbids Big Bang | 1.0.1 | 3/10 | Reaches its title or menus | auto |  |
| TheBotSquad | 1.1.0 | 3/10 | Reaches its title or menus | auto |  |
| Hunter Sam 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Ice Age | 1.13.911 | 3/10 | Reaches its title or menus | auto | 3: `-[UIWindow setLevel:]`, `@selector(isForMainFrame)`, … |
| Mafia Wars 1.4 | 1.4 | 3/10 | Reaches its title or menus | auto |  |
| Darkness Reborn | 1.3.7 | 3/10 | Reaches its title or menus | auto | 2: `@selector(attributes)`, `@selector(setSampleCount:)` |
| DRAGON QUEST II | 1.0.5 | 3/10 | Reaches its title or menus | auto |  |
| FINAL FANTASY DIMENSIONS II | 1.0.1 | 3/10 | Reaches its title or menus | auto |  |
| Fruit Ninja HD | 1.3 | 3/10 | Reaches its title or menus | auto |  |
| Gameloft Action Pack | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Garfield's Wild Ride | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Guitar Hero | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Gun Bros. | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Halo Waypoint | 1.2 | 3/10 | Reaches its title or menus | auto |  |
| Indestructible | 0.1.0 | 3/10 | Reaches its title or menus | auto | 2: `-[ADBannerView adSpace]`, `-[ADInterstitialAd adSpace]` |
| Micro Battles 3 | 1.00.0 | 3/10 | Reaches its title or menus | auto |  |
| Island Tribe 2 | 1.055 | 3/10 | Reaches its title or menus | auto |  |
| MAPPY by NAMCO | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Minecraft: Pocket Edition | 0.16.1 | 3/10 | Reaches its title or menus | auto | 2: `-[NSDictionary getObjects:andKeys:]`, `@selector(debugQuickLookObject)` |
| NOVA | 1.1.0 | 3/10 | Reaches its title or menus | auto |  |
| SAS 4 | 1.6.1 | 3/10 | Reaches its title or menus | auto | 1: `@selector(openURL:completionHandler:)` |
| SAS 4 1.9 | 1.9 | 3/10 | Reaches its title or menus | auto | 2: `@selector(openURL:completionHandler:)`, `@selector(valueForAttribute:)` |
| SpongeBob: Sponge on the Run | 77 | 3/10 | Reaches its title or menus | auto | 1: `@selector(attributes)` |
| Stick Hero | 1.5 | 3/10 | Reaches its title or menus | auto | 1: `@selector(setNetworks:)` |
| Streaker Run | 1.7.3 | 3/10 | Reaches its title or menus | auto |  |
| 太鼓の達人 | 1.1.0 | 3/10 | Reaches its title or menus | auto |  |
| Terraria | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Tony Hawk | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Trials Frontier | 1.1.0 | 3/10 | Reaches its title or menus | auto | 1: `-[UITableViewCell setShouldIndentWhileEditing:]` |
| Watch_Dogs Companion: ctOS Mobile | 1.3 | 3/10 | Reaches its title or menus | auto |  |
| Zombie Lane 1.4.4 | 1.4.4 | 3/10 | Reaches its title or menus | auto |  |
| Wipeout 2 | 1.0.2 | 3/10 | Reaches its title or menus | auto |  |
| SwordAndPoker | 1.1 | 3/10 | Reaches its title or menus | auto |  |
| ４２８ ～封鎖された渋谷で～ | 1.0.1 | 3/10 | Reaches its title or menus | auto |  |
| gta3 | 1.3.4 | 3/10 | Reaches its title or menus | auto | 1: `@selector(valueForAttribute:)` |
| Asphalt 7: Heat | 1.0.0 | 2/10 | Reaches the title screen (first start takes about a minute) | by hand |  |
| Iron Man 2 HD (iPad) | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Zombie Infection | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Splinter Cell: Conviction | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Crash Bandicoot Nitro Kart 2 | 1.0.4 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand |  |
| Shrek Kart | 1.0.7 | 2/10 | Plays its intro movie | by hand |  |
| Spider-Man: Total Mayhem | 1.0.1 | 2/10 | Plays its intro movie | by hand |  |
| Geometry Wars 3: Dimensions | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Gangstar: West Coast Hustle | 1.0.3 | 2/10 | Plays its intro movie | by hand |  |
| Battle Sheep | 1.4 | 2/10 | Starts and shows the OpenFeint prompt | by hand |  |
| Transformers: Revenge of the Fallen CyberToy | 1.8.0 | 2/10 | Reaches the title screen | by hand |  |
| Theme Park | 1.8.2 | 2/10 | Reaches its age check screen | by hand |  |
| The Amazing Race | 1337 | 2/10 | Plays its intro movie | by hand |  |
| Family Feud Decades | 1.0 | 2/10 | Plays its intro movie | by hand |  |
| Tony Hawk's Pro Skater 2 | 1.2.1 | 2/10 | Plays its intro movie | by hand |  |
| LEGO Juniors Quest | 2.0.0.3 | 2/10 | Reaches the title screen | by hand |  |
| PAC-MAN (iPad) | 1.0.2 | 2/10 | Reaches the title screen | by hand |  |
| Real Soccer 2010 | 1.1.0 | 2/10 | Plays its intro | by hand |  |
| Splatterhouse | 1.1.0 | 2/10 | Plays its intro | by hand |  |
| N.O.V.A. 2 | 1.0.0 | 2/10 | Plays its intro cutscene | by hand |  |
| Final Fantasy II | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Rally-X Rumble | 1.2.0 | 2/10 | Reaches the title screen | by hand |  |
| Inspector Gadget Lite | 1.0.0 | 2/10 | Reaches the language selection | by hand |  |
| Ferrari GT: Evolution | 1.1.0 | 2/10 | Plays its intro movie | by hand |  |
| Pong World | 1.2 | 2/10 | Plays its intro comic | by hand |  |
| SpongeBob JellyFish Jam | 3.0 | 2/10 | Reaches the language menu | by hand |  |
| Bomberman Dojo | 1.0.1 | 2/10 | Plays its intro story | by hand |  |
| Max Payne Mobile | 1.0.1 | 2/10 | Plays its intro | by hand |  |
| The Game of Life | 1.0.0 | 2/10 | Reaches the language and sound setup | by hand |  |
| Arcane Stones | 1.0 | 2/10 | Reaches the title screen | by hand |  |
| SpongeBob Tickler Lite | 1.20 | 2/10 | Reaches its start screen | by hand |  |
| Jurassic Park Builder | 1.0 | 2/10 | Reaches the title screen | by hand | 1: `-[ADBannerView adSpace]` |
| The Walking Dead | 1.0.59 | 2/10 | Reaches the title screen | by hand |  |
| Invaders HD (iPad) | 1.0.1 | 2/10 | Starts; the game screen shows behind an OpenFeint welcome panel that draws incompletely | by hand |  |
| Call of Duty: Black Ops Zombies | 1.3.1 | 2/10 | Title screen | by hand |  |
| The Idolm@ster Mobile i | 1.4.1 | 2/10 | Title screen | by hand |  |
| Bravoman: Binja Bash! | 1.01 | 2/10 | Plays its intro comic | by hand | 1: `@selector(valueForAttribute:)` |
| Final Fantasy VI | 1.0.1 | 2/10 | Title screen | by hand | 1: `-[UIView willRemoveSubview:]` |
| Jump Fever | 1.6.1 | 2/10 | Age entry screen | by hand |  |
| Time Crisis 2nd Strike HD (iPad) | 1.4.0 | 2/10 | Upgrade notice, then plays its intro movie | by hand |  |
| Galaga Wars | 2.2.3 | 2/10 | Black screen | by hand | 6: `@selector(attributes)`, `@selector(setArrayLength:)`, … |
| Assassin's Creed 2 Experience | 1.0 | 2/10 | Stays on its first screen | auto | 1: `+[NSDate dateWithNaturalLanguageString:]` |
| Theme Park 1.7.2 | 1.7.2 | 2/10 | Stays on its first screen | auto | 1: `@selector(interstitialAd)` |
| Bomb Squad | 1.1 | 2/10 | Stays on its first screen | auto |  |
| MicroDJ | 1.2 | 2/10 | Stays on its first screen | auto |  |
| Beatbox | 1.0.1 | 2/10 | Stays on its first screen | auto |  |
| ZombiU | 1.1.1 | 2/10 | Stays on its first screen | auto | 2: `-[AVAssetWriterInput setNaturalSize:]`, `-[AVMutableComposition setNaturalSize:]` |
| Jurassic Park | 4.9.0 | 2/10 | Stays on its first screen | auto |  |
| Epic Run | 1.0.0 | 2/10 | Freezes after its first screens | auto | 2: `@selector(dataType)`, `@selector(valueForAttribute:)` |
| MicroPool | 1.0 | 2/10 | Stays on its first screen | auto |  |
| SAS 3 | 1.3.5 | 2/10 | Stays on its first screen | auto |  |
| Akinator | 4.8 | 2/10 | Stays on its first screen | auto |  |
| Bubble Island | 3.0.2 | 2/10 | Stays on its first screen | auto |  |
| Dungeon Raid | 1.3.4 | 2/10 | Stays on its first screen | auto |  |
| Galaxy Life: Pocket Adventures | 35.1 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand |  |
| FarmVille | 2.01 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 2: `-[NSManagedObject didAccessValueForKey:]`, `-[NSManagedObject willAccessValueForKey:]` |
| Mafia Wars | 1.73 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand |  |
| CityVille Hometown | 1.035.14141 | 1/10 | Starts, then stops at its "connection lost" screen (online-only game) | by hand | 1: `@selector(adSpace)` |
| The Sims FreePlay | 1.0.1 | 1/10 | Starts, then stops at its "unable to connect" screen (online-only game) | by hand | 2: `-[ADBannerView adSpace]`, `-[ADInterstitialAd adSpace]` |
| Minion Rush | 1.0.0 | 1/10 | Starts, then stops at its "no internet connection" screen (downloads its content online) | by hand |  |
| Assassin's Creed Memories | 1.0 | 1/10 | Starts, then stops at its "unable to connect to server" alert (online-only game) | by hand | 1: `-[UITableViewCell setShouldIndentWhileEditing:]` |
| RollerCoaster Tycoon 4 Mobile | 1.1.1 | 1/10 | Starts, then stops at its "connection error" screen (online-only game) | by hand |  |
| Kingdoms | 1.0.4 | 1/10 | Stops: message retain sent to invalid object 0x1067dde0 (isa 0x1314e520) | by hand | 1: `-[UIView didAddSubview:]` |
| Spooky Pop | 0.2.10 | 1/10 | Needs its online service | auto |  |
| Tom Clancy's H.A.W.X | 1.1.3 | 0/10 | Crashes at start: READ_UNMAPPED | by hand |  |
| Valiant Hearts: The Great War | 1.0.2 | 0/10 | Crashes at start: WRITE_UNMAPPED | by hand | 1: `@selector(valueForAttribute:)` |
| FF1 | 1.0.4 | 0/10 | 64-bit only | auto |  |
| Mr. Robot:1.51exfiltrati0n.ipa | 1.0.6 | 0/10 | Draws nothing in 65 s | auto | 5: `-[UIWindow setLevel:]`, `@selector(attributes)`, … |
| Snoopy's Town | 4.3.8 | 0/10 | 64-bit only | auto |  |
| RabbidsAppisodes | 1.18 | 0/10 | 64-bit only | auto |  |
| Rayman | 4.0 | 0/10 | 64-bit only | auto |  |
| スパロボDD | 4.10.1 | 0/10 | 64-bit only | auto |  |

Online features such as leaderboards, ads and in-app purchases act as if the device had no internet connection.

A game that is not listed may still work. If you try one, a [bug report](../../issues) with the result helps a lot, whether it works or not.
