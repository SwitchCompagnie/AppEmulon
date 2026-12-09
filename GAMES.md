# Tested games

This list shows every game tested with AppEmulon so far, and how far each one gets.

Each game was tested with the version shown. Another version of the same game may behave differently, so use that one if you can.

**Score** (out of 10): 10 perfect, the whole game plays at full speed with sound · 8–9 playable, minor issues ·
6–7 playable with noticeable issues (slow, glitches) · 4–5 reaches gameplay but hard to play · 3 menus only ·
2 title screen or intro only · 1 starts then stops (online-only or blocked) · 0 does not start.

The table below is generated from [`compat/games.toml`](compat/games.toml) by `appemulon compat scan`, which starts
every game it has an IPA for. **Checked** says whether a person rated the game (by hand) or the scan did (auto: never
more than 3, since it cannot play). **Not implemented** counts what the game imports or calls that AppEmulon does
not provide yet (functions, constants, and methods no AppEmulon class answers; the method count is approximate).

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
| Asphalt 5 | 1.1.0 | 8/10 | Playable | by hand | 1: `@selector(send:ofLength:)` |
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
| Michael Jackson: The Experience HD | 1.0.3 | 5/10 | Reaches the dance gameplay; controls not tested | by hand | 1: `@selector(parseData:bufferLength:)` |
| Ninja (Ketchapp) | 1.1.1 | 4/10 | Reaches gameplay | by hand | 40: `@selector(adContentSize)`, `@selector(adMobInfo)`, … |
| Tekken Bowl | 1.0.2 | 4/10 | Reaches gameplay | by hand |  |
| Alert Meteor 2 | 1.3 | 4/10 | Reaches gameplay | by hand |  |
| The Simpsons Arcade | 1.1.43 | 4/10 | Reaches gameplay | by hand |  |
| Despicable Me: Minion Mania | 1.1.0 | 4/10 | Reaches the first level | by hand |  |
| Zombie Carnaval | 1.0.0 | 3/10 | Reaches the main menu | by hand | 2: `@selector(hitDispatched:)`, `@selector(parseData:bufferLength:)` |
| The Karate Kid | 2.0 | 3/10 | Reaches the main menu | by hand |  |
| Minecraft – Pocket Edition Lite | 0.1.2 | 3/10 | Reaches the main menu | by hand |  |
| Beyond: Touch | 1.04 | 3/10 | Reaches the main menu | by hand | 3: `@selector(dictionaryWithQueryOfUrl:)`, `@selector(images)`, … |
| Tentacles: Enter the Dolphin | 1.1 | 3/10 | Reaches the main menu | by hand | 5: `@selector(adCreative)`, `@selector(adSpace)`, … |
| Geometry Dash Lite | 1.0 | 3/10 | Reaches the main menu | by hand | 14: `@selector(onAchievementsDescLoaded:)`, `@selector(onAchievementsLoaded:)`, … |
| Alpine Racer | 1.0.0 | 3/10 | Reaches the character selection | by hand |  |
| Sky Gamblers: Air Supremacy | 1.0.1 | 3/10 | Reaches the main menu | by hand | 7: `@selector(appName)`, `@selector(dataAvailable)`, … |
| SpongeBob Kart | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| The Sims 3 | 1.0.84 | 3/10 | Reaches the main menu | by hand |  |
| Bejeweled 2 | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Super Hockey | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Candy Ninja 2 | 1.1 | 3/10 | Reaches the main menu | by hand | 10: `@selector(JSONDataRepresentation)`, `@selector(initEx:)`, … |
| SAS: Zombie Assault 3 | 2.025 | 3/10 | Reaches the loadout menu | by hand | 38: `@selector(adContentSize)`, `@selector(adUnitID)`, … |
| Jumping Knights | 1.2.0 | 3/10 | Reaches the main menu | by hand |  |
| Transformers: Dark of the Moon HD (iPad) | 1.0.0 | 3/10 | Reaches the main menu | by hand | 9: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Reckless Racing 2 | 1.0.7 | 3/10 | Reaches the profile menu | by hand |  |
| Trainz Driver | 1.1.4.1 | 3/10 | Reaches the main menu | by hand | 1: `@selector(proxyForJson)` |
| Bomberman Touch 2: Volcano Party | 2.0 | 3/10 | Reaches the main menu | by hand | 20: `@selector(completedChallengeScreenClosed)`, `@selector(customLoader:)`, … |
| BMW Sauber F1 Team Racing 09 | 1.0.2 | 3/10 | Reaches the title menu | by hand | 2: `@selector(cycleSoundCoreDetection)`, `@selector(drawScrollText)` |
| contr2BrothersSupper (IceFish) | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Back to the Future: The Game (iPad) | 1.4.20 | 3/10 | Reaches the episode menu (the Play button shows in Russian) | by hand |  |
| MotoHeroz | 1.0 | 3/10 | Reaches the main menu | by hand | 3: `@selector(parseData:bufferLength:)`, `@selector(proxyForJson)`, … |
| SAS: Zombie Assault TD | 1.3 | 3/10 | Reaches the main menu | by hand | 28: `@selector(adMobInfo)`, `@selector(adWithFrame:type:apid:delegate:loadAd:startTimer:)`, … |
| Fast & Furious Adrenaline | 1.0.0 | 3/10 | Reaches the race selection | by hand |  |
| Cube Run II | 1.0 | 3/10 | Reaches the menu | by hand |  |
| Glow Hockey | 2.2.4 | 3/10 | Reaches the menu (use the turn button on the left to hold it upright) | by hand |  |
| Galaxy Life: Pocket Adventures (iOS 4 version) | 1.2.7 | 3/10 | Reaches the main menu and options | by hand |  |
| Monsters Run | 1.3.1 | 3/10 | Main menu | by hand | 43: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| SpongeBob Bikini Bottom Sports | 1.0 | 3/10 | Main menu | by hand | 2: `@selector(dataAvailable)`, `@selector(dataUnavailable)` |
| Kinectimals | 1.1 | 3/10 | Main menu | by hand |  |
| Hungry Shark Evolution | 1.0.1 | 3/10 | Main menu | by hand | 14: `@selector(adCreative)`, `@selector(adSpace)`, … |
| LEGO 4+ | 1.0 | 3/10 | Main menu | by hand |  |
| Lost Oddies | 1.0.3 | 3/10 | Main menu | by hand | 4: `@selector(adType)`, `@selector(initWithAdType:)`, … |
| The Dark Knight Rises | 1.0.0 | 3/10 | Main menu (first loading takes about a minute and a half) | by hand | 2: `@selector(initTextInput:)`, `@selector(removeTextField:)` |
| Battlefield: Bad Company 2 (iPad) | 1.0.2 | 3/10 | Main menu | by hand | 2: `@selector(onSocket:wantsRunLoopForNewSocket:)`, `@selector(proxyForJson)` |
| RollerCoaster Tycoon Classic | 1.1.4 | 3/10 | Main menu and expansion shop; slow (about 5 fps) | by hand | 141: `@selector(allocBatch:withEntity:count:)`, `@selector(allocWithEntity:)`, … |
| Voltron: Defender of the Universe | 1.0 | 3/10 | Main menu | by hand |  |
| Playhouse | 1.2.0 | 3/10 | Reaches its title or menus | by hand | 141: `@selector(addCompletedHandler:)`, `@selector(addTextFieldWithConfigurationHandler:)`, … |
| Micro Machines | 1.0.0 | 3/10 | Reaches its title or menus | by hand | 153: `@selector(CB_viewControllerForPresentation)`, `@selector(ErrorMessage:)`, … |
| RoboCop™ | 1.0.2 | 3/10 | Reaches its title or menus | by hand | 48: `@selector(displayForApid:fromViewController:withOrientation:onCompletion:)`, `@selector(displayFromViewController:)`, … |
| iZombieland | 1.4.9 | 3/10 | Reaches its title or menus | auto | 1: `@selector(imageWithSize:)` |
| Vector for iPhone | 1.0.3 | 3/10 | Reaches its title or menus | auto | 5: `@selector(adContentSize)`, `@selector(proxyForJson)`, … |
| Story Game | 1.4 | 3/10 | Reaches its title or menus | auto | 58: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Bongo Touch | 1.12 | 3/10 | Reaches its title or menus | auto | 9: `@selector(batchNodeInitialization)`, `@selector(controlBot)`, … |
| Call of Duty: Black Ops Zombies 1.0.0 | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Call of Duty | 1.4.1 | 3/10 | Reaches its title or menus | auto | 180: `@selector(addGroupsObject:)`, `@selector(addMacroArray)`, … |
| Victory Day | 1.2.7 | 3/10 | Reaches its title or menus | auto |  |
| Men in Black 3 | 1.0.0 | 3/10 | Reaches its title or menus | auto | 30: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| James Bond: World of Espionage | 0.1.0 | 3/10 | Reaches its title or menus | auto | 163: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Transformers: Alliance 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Transformers: Alliance 3 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Transformers: Defiance 1 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| StormBorn | 4.39.109 | 3/10 | Reaches its title or menus | auto | 237: `@selector(adSizeNamed:)`, `@selector(addCompletedHandler:)`, … |
| Ava's Quest | 1.2 | 3/10 | Reaches its title or menus | auto | 26: `@selector(adType)`, `@selector(attributesWithString:)`, … |
| FINAL FANTASY AGITO | 15.0.0 | 3/10 | Reaches its title or menus | auto | 7: `@selector(adType)`, `@selector(id)`, … |
| Rabbids Big Bang | 1.0.1 | 3/10 | Reaches its title or menus | auto | 60: `_SecIdentityCopyCertificate`, `@selector(application:pw_didFailToRegisterForRemoteNotificationsWithError:)`, … |
| Hunter Sam 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Mafia Wars 1.4 | 1.4 | 3/10 | Reaches its title or menus | auto | 2: `@selector(proxyForJson)`, `@selector(requestWasCancelled:)` |
| DRAGON QUEST II | 1.0.5 | 3/10 | Reaches its title or menus | auto | 4: `@selector(allocBatch:withEntity:count:)`, `@selector(allocWithEntity:)`, … |
| FINAL FANTASY DIMENSIONS II | 1.0.1 | 3/10 | Reaches its title or menus | auto | 4: `@selector(allocBatch:withEntity:count:)`, `@selector(allocWithEntity:)`, … |
| Gameloft Action Pack | 1.0.0 | 3/10 | Reaches its title or menus | auto |  |
| Guitar Hero | 1.0.0 | 3/10 | Reaches its title or menus | auto | 321: `@selector(accountInfo)`, `@selector(anonymousDemonWareAccount)`, … |
| Halo Waypoint | 1.2 | 3/10 | Reaches its title or menus | auto | 2: `@selector(isDeviceOrientationAvailable)`, `@selector(proxyForJson)` |
| Micro Battles 3 | 1.00.0 | 3/10 | Reaches its title or menus | auto | 4: `@selector(allocBatch:withEntity:count:)`, `@selector(allocWithEntity:)`, … |
| MAPPY by NAMCO | 1.0.0 | 3/10 | Reaches its title or menus | auto | 13: `@selector(TWconnectionFinished:)`, `@selector(TWimageReceived:forRequest:)`, … |
| NOVA | 1.1.0 | 3/10 | Reaches its title or menus | auto | 3: `@selector(GetWindow)`, `@selector(hideOpenGLView)`, … |
| SAS 4 | 1.6.1 | 3/10 | Reaches its title or menus | auto | 112: `_SecIdentityCopyCertificate`, `_SecPKCS12Import`, … |
| SAS 4 1.9 | 1.9 | 3/10 | Reaches its title or menus | auto | 97: `_SecIdentityCopyCertificate`, `_SecPKCS12Import`, … |
| SpongeBob: Sponge on the Run | 77 | 3/10 | Reaches its title or menus | auto | 177: `@selector(GetAdvertisingAvailable)`, `@selector(GetAdvertisingID)`, … |
| Stick Hero | 1.5 | 3/10 | Reaches its title or menus | auto | 51: `@selector(adService)`, `@selector(applifierImpact:completedVideoWithRewardItemKey:videoWasSkipped:)`, … |
| Streaker Run | 1.7.3 | 3/10 | Reaches its title or menus | auto | 66: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| 太鼓の達人 | 1.1.0 | 3/10 | Reaches its title or menus | auto |  |
| Terraria | 1.0 | 3/10 | Reaches its title or menus | auto | 17: `@selector(facebookViewControllerCancelWasPressed:)`, `@selector(facebookViewControllerDoneWasPressed:)`, … |
| Tony Hawk | 1.0.0 | 3/10 | Reaches its title or menus | auto | 43: `@selector(Kochava_adLoaded::)`, `@selector(adType)`, … |
| Trials Frontier | 1.1.0 | 3/10 | Reaches its title or menus | auto | 16: `@selector(asynchAchievementCallFinished:)`, `@selector(discussionsToFriends)`, … |
| Watch_Dogs Companion: ctOS Mobile | 1.3 | 3/10 | Reaches its title or menus | auto | 6: `@selector(doNothingAtAll:)`, `@selector(newSocketQueueForConnectionFromAddress:onSocket:)`, … |
| Zombie Lane 1.4.4 | 1.4.4 | 3/10 | Reaches its title or menus | auto | 52: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Wipeout 2 | 1.0.2 | 3/10 | Reaches its title or menus | auto | 35: `@selector(adType)`, `@selector(elementId)`, … |
| SwordAndPoker | 1.1 | 3/10 | Reaches its title or menus | auto |  |
| Asphalt 7: Heat | 1.0.0 | 2/10 | Reaches the title screen (first start takes about a minute) | by hand | 6: `@selector(base64EncodingWithLineLength:)`, `@selector(customDrawViewForLoading)`, … |
| Iron Man 2 HD (iPad) | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Zombie Infection | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Splinter Cell: Conviction | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Crash Bandicoot Nitro Kart 2 | 1.0.4 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand |  |
| Shrek Kart | 1.0.7 | 2/10 | Plays its intro movie | by hand | 3: `@selector(GetWindow)`, `@selector(hideOpenGLView)`, … |
| Spider-Man: Total Mayhem | 1.0.1 | 2/10 | Plays its intro movie | by hand |  |
| Geometry Wars 3: Dimensions | 1.0.0 | 2/10 | Reaches the title screen | by hand | 17: `_SecIdentityCopyCertificate`, `_SecPKCS12Import`, … |
| Gangstar: West Coast Hustle | 1.0.3 | 2/10 | Plays its intro movie | by hand |  |
| Battle Sheep | 1.4 | 2/10 | Starts and shows the OpenFeint prompt | by hand | 32: `@selector(adUnitID)`, `@selector(adWithFrame:type:apid:delegate:loadAd:startTimer:)`, … |
| Transformers: Revenge of the Fallen CyberToy | 1.8.0 | 2/10 | Reaches the title screen | by hand |  |
| Theme Park | 1.8.2 | 2/10 | Reaches its age check screen | by hand | 20: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| The Amazing Race | 1337 | 2/10 | Plays its intro movie | by hand |  |
| Family Feud Decades | 1.0 | 2/10 | Plays its intro movie | by hand |  |
| Tony Hawk's Pro Skater 2 | 1.2.1 | 2/10 | Plays its intro movie | by hand |  |
| LEGO Juniors Quest | 2.0.0.3 | 2/10 | Reaches the title screen | by hand | 5: `@selector(activeVideoMaxFrameDuration:)`, `@selector(adType)`, … |
| PAC-MAN (iPad) | 1.0.2 | 2/10 | Reaches the title screen | by hand |  |
| Real Soccer 2010 | 1.1.0 | 2/10 | Plays its intro | by hand | 2: `@selector(UIImageToGameImageBuffer:piGameImageLenght:pUIImage:)`, `@selector(terminate)` |
| Splatterhouse | 1.1.0 | 2/10 | Plays its intro | by hand | 11: `@selector(achievementResetResult:)`, `@selector(achievementSubmitted:error:)`, … |
| N.O.V.A. 2 | 1.0.0 | 2/10 | Plays its intro cutscene | by hand | 6: `@selector(GetWindow)`, `@selector(dismiss)`, … |
| Final Fantasy II | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Rally-X Rumble | 1.2.0 | 2/10 | Reaches the title screen | by hand | 3: `@selector(appdv_proxyForJson)`, `@selector(dismiss)`, … |
| Inspector Gadget Lite | 1.0.0 | 2/10 | Reaches the language selection | by hand |  |
| Ferrari GT: Evolution | 1.1.0 | 2/10 | Plays its intro movie | by hand |  |
| Pong World | 1.2 | 2/10 | Plays its intro comic | by hand | 24: `@selector(JSONDataRepresentation)`, `@selector(adViewForSlotNamed:delegate:refreshInterval:)`, … |
| SpongeBob JellyFish Jam | 3.0 | 2/10 | Reaches the language menu | by hand |  |
| Bomberman Dojo | 1.0.1 | 2/10 | Plays its intro story | by hand | 24: `@selector(automaticallyRequestAuthenticationWithToken:)`, `@selector(bragAboutAchievement:overridePrepopulatedText:overrideOriginalMessage:)`, … |
| Max Payne Mobile | 1.0.1 | 2/10 | Plays its intro | by hand | 1: `@selector(proxyForJson)` |
| The Game of Life | 1.0.0 | 2/10 | Reaches the language and sound setup | by hand |  |
| Arcane Stones | 1.0 | 2/10 | Reaches the title screen | by hand | 1: `@selector(makePieceNamed:)` |
| SpongeBob Tickler Lite | 1.20 | 2/10 | Reaches its start screen | by hand |  |
| Jurassic Park Builder | 1.0 | 2/10 | Reaches the title screen | by hand | 8: `@selector(adCreative)`, `@selector(adSpace)`, … |
| The Walking Dead | 1.0.59 | 2/10 | Reaches the title screen | by hand |  |
| Invaders HD (iPad) | 1.0.1 | 2/10 | Starts; the game screen shows behind an OpenFeint welcome panel that draws incompletely | by hand | 19: `@selector(completedChallengeScreenClosed)`, `@selector(customLoader:)`, … |
| Call of Duty: Black Ops Zombies | 1.3.1 | 2/10 | Title screen | by hand | 1: `@selector(proxyForJson)` |
| The Idolm@ster Mobile i | 1.4.1 | 2/10 | Title screen | by hand | 5: `@selector(proxyForJson)`, `@selector(setTitleTextAttributes::)`, … |
| Bravoman: Binja Bash! | 1.01 | 2/10 | Plays its intro comic | by hand | 17: `@selector(application:pw_didFailToRegisterForRemoteNotificationsWithError:)`, `@selector(application:pw_didFinishLaunchingWithOptions:)`, … |
| Final Fantasy VI | 1.0.1 | 2/10 | Title screen | by hand | 2: `@selector(getDateReceivedServerDate:result:dateString:date:)`, `@selector(resourceDownloaderNoticeProgress:processingIndex:totalResourceCount:processingFilename:receivedDataLength:totalDataLength:progress:)` |
| Jump Fever | 1.6.1 | 2/10 | Age entry screen | by hand | 92: `@selector(actionBarViewForState:)`, `@selector(adControllerForPlaylistItem:placement:)`, … |
| Time Crisis 2nd Strike HD (iPad) | 1.4.0 | 2/10 | Upgrade notice, then plays its intro movie | by hand | 1: `@selector(adController:actionModelForAdClickWithResults:)` |
| Galaga Wars | 2.2.3 | 2/10 | Black screen | by hand | 153: `@selector(addCompletedHandler:)`, `@selector(allocBatch:withEntity:count:)`, … |
| Death Dome | 0.3.0 | 2/10 | Black screen | auto | 16: `@selector(GetDeviceToken)`, `@selector(adMarvelObfuscateUDID)`, … |
| 007 Pack | 1.0 | 2/10 | Stays on its first screen | auto |  |
| 1 vs 100 | 1.1.1 | 2/10 | Black screen | auto |  |
| Asphalt 9: Legends | 0.2.9 | 2/10 | Black screen | auto | 232: `@selector(ISAES256DecryptWithKey:)`, `@selector(ISAES256EncryptWithKey:)`, … |
| Assassin's Creed 2 Experience | 1.0 | 2/10 | Stays on its first screen | auto | 2: `@selector(dateWithNaturalLanguageString:)`, `@selector(proxyForJson)` |
| Circus Atari | 1.4.0 | 2/10 | Stays on its first screen | auto | 30: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Theme Park 1.7.2 | 1.7.2 | 2/10 | Stays on its first screen | auto | 38: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Galaxy Squad | 1.0 | 2/10 | Stays on its first screen | auto |  |
| Bomb Squad | 1.1 | 2/10 | Stays on its first screen | auto | 10: `@selector(completedChallengeScreenClosed)`, `@selector(isOpenFeintNotificationAllowed:)`, … |
| MicroDJ | 1.2 | 2/10 | Stays on its first screen | auto | 18: `@selector(JSONDataRepresentation)`, `@selector(adUnitID)`, … |
| Call of Mini™ Zombies 2 | 1.0 | 2/10 | Black screen | auto |  |
| TheBotSquad | 1.1.0 | 2/10 | Stays on its first screen | auto | 10: `@selector(application:pw_didFailToRegisterForRemoteNotificationsWithError:)`, `@selector(application:pw_didFinishLaunchingWithOptions:)`, … |
| ZombiU | 1.1.1 | 2/10 | Stays on its first screen | auto | 13: `@selector(dialogCompleteWithUrl:)`, `@selector(initWithURL:parameters:requestMethod:)`, … |
| Ice Age | 1.13.911 | 2/10 | Freezes after its first screens | auto | 190: `@selector(adAvailabilityResponse:forZone:withError:)`, `@selector(adControllerForPlaylistItem:placement:)`, … |
| Darkness Reborn | 1.3.7 | 2/10 | Stays on its first screen | auto | 199: `@selector(ETag)`, `@selector(absn)`, … |
| Fruit Ninja HD | 1.3 | 2/10 | Stays on its first screen | auto | 22: `@selector(automaticallyRequestAuthenticationWithToken:)`, `@selector(bragAboutAchievement:overridePrepopulatedText:overrideOriginalMessage:)`, … |
| Garfield's Wild Ride | 1.0.0 | 2/10 | Black screen | auto | 5: `@selector(dialogCompleteWithUrl:)`, `@selector(enabled)`, … |
| Gun Bros. | 1.0.0 | 2/10 | Black screen | auto | 21: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Indestructible | 0.1.0 | 2/10 | Stays on its first screen | auto | 8: `@selector(HandleUpdate:)`, `@selector(adCreative)`, … |
| Island Tribe 2 | 1.055 | 2/10 | Freezes after its first screens | auto | 15: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Jurassic Park | 4.9.0 | 2/10 | Stays on its first screen | auto | 88: `@selector(activityViewControllerContentUnavailable:)`, `@selector(allocBatch:withEntity:count:)`, … |
| Epic Run | 1.0.0 | 2/10 | Freezes after its first screens | auto | 192: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| MicroPool | 1.0 | 2/10 | Stays on its first screen | auto |  |
| SAS 3 | 1.3.5 | 2/10 | Stays on its first screen | auto | 11: `@selector(aDate)`, `@selector(getDeveloperNavigationController:)`, … |
| ４２８ ～封鎖された渋谷で～ | 1.0.1 | 2/10 | Stays on its first screen | auto | 3: `@selector(TransWipeAlphaMovie)`, `@selector(TransWipeReduce)`, … |
| Galaxy Life: Pocket Adventures | 35.1 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand |  |
| FarmVille | 2.01 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 159: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Mafia Wars | 1.73 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 1: `@selector(proxyForJson)` |
| CityVille Hometown | 1.035.14141 | 1/10 | Starts, then stops at its "connection lost" screen (online-only game) | by hand | 34: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| The Sims FreePlay | 1.0.1 | 1/10 | Starts, then stops at its "unable to connect" screen (online-only game) | by hand | 31: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Minion Rush | 1.0.0 | 1/10 | Starts, then stops at its "no internet connection" screen (downloads its content online) | by hand | 56: `@selector(HOOK_touchesEnded:withEvent:)`, `@selector(JSONString)`, … |
| Assassin's Creed Memories | 1.0 | 1/10 | Starts, then stops at its "unable to connect to server" alert (online-only game) | by hand | 11: `@selector(adType)`, `@selector(asynchAchievementCallFinished:)`, … |
| RollerCoaster Tycoon 4 Mobile | 1.1.1 | 1/10 | Starts, then stops at its "connection error" screen (online-only game) | by hand | 83: `@selector(addMacroArray)`, `@selector(addTagArray)`, … |
| Kingdoms | 1.0.4 | 1/10 | Stops: message retain sent to invalid object 0x1067dde0 (isa 0x1314e520) | by hand | 30: `@selector(HandleMaintenanceNotification:okBtn:optional:)`, `@selector(allocBatch:withEntity:count:)`, … |
| Spooky Pop | 0.2.10 | 1/10 | Needs its online service | auto | 31: `@selector(applicationLogForCrashManager:)`, `@selector(facebookViewControllerCancelWasPressed:)`, … |
| Geometry Dash Meltdown | 1.00 | 1/10 | Stops: uncaught exception 'NSInvalidArgumentException', reason: '*** -[AVAssetWriter addInput:]… | auto | 108: `@selector(accessTokenData)`, `@selector(addCompletedHandler:)`, … |
| BMW Motorsport Magazine | 1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Bloons TD Battles | 1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Bubble Birds HD 2.0 | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Real Racing GTI | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Beatbox | 1.0.1 | 0/10 | Crashes at start: READ_UNMAPPED | auto | 6: `@selector(onCloseDialog)`, `@selector(proxyForJson)`, … |
| WATCH_DOGS Live | 1.0.4 | 0/10 | Encrypted (FairPlay) | auto |  |
| FarmVille 2: Country Escape | 1.5.46 | 0/10 | Encrypted (FairPlay) | auto |  |
| FF1 | 1.0.4 | 0/10 | 64-bit only | auto |  |
| FINAL FANTASY Ⅸ | 1.4.9 | 0/10 | Encrypted (FairPlay) | auto |  |
| Game of Thrones - A Telltale Games Series | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Ghost Recon Network (featuring GunSmith) | 1.2 | 0/10 | Encrypted (FairPlay) | auto |  |
| Tom Clancy's H.A.W.X | 1.1.3 | 0/10 | Crashes at start: READ_UNMAPPED | auto |  |
| McDonald's | 5.5.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Minecraft: Pocket Edition | 0.16.1 | 0/10 | Missing: TCUILaunchDelegate, TCUIManager, XBLCll and 5 more | auto |  |
| Monster Life - Collect and battle cute mini monsters! | 1.1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Mr. Robot:1.51exfiltrati0n.ipa | 1.0.6 | 0/10 | Draws nothing in 65 s | auto | 134: `@selector(adType)`, `@selector(addCompletedHandler:)`, … |
| NCIS: Hidden Crimes | 2.0.6 | 0/10 | Encrypted (FairPlay) | auto |  |
| Snoopy's Town | 4.3.8 | 0/10 | 64-bit only | auto |  |
| Pinball Arcade | 3.2.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| RabbidsAppisodes | 1.18 | 0/10 | 64-bit only | auto |  |
| Rayman | 4.0 | 0/10 | 64-bit only | auto |  |
| Rider | 1.2.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Street Racing | 1.72 | 0/10 | Encrypted (FairPlay) | auto |  |
| Geometry Dash SubZero | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Talking Tom & Ben News for iPad | 1.0.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Talking Tom Cat 2 for iPad | 4.7 | 0/10 | Encrypted (FairPlay) | auto |  |
| Valiant Hearts: The Great War | 1.0.2 | 0/10 | Crashes at start: WRITE_UNMAPPED | auto | 66: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| スパロボDD | 4.10.1 | 0/10 | 64-bit only | auto |  |
| Akinator | 4.8 | 0/10 | Missing: CAEmitterCell, CAEmitterLayer, NSMappingModel and 2 more | auto |  |

Online features such as leaderboards, ads and in-app purchases act as if the device had no internet connection.

A game that is not listed may still work. If you try one, a [bug report](../../issues) with the result helps a lot, whether it works or not.
