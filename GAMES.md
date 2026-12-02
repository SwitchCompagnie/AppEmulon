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
| Asphalt 5 | 1.1.0 | 8/10 | Playable | by hand | 4: `@selector(getInputStream:outputStream:)`, `@selector(invalidProductIdentifiers)`, … |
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
| Michael Jackson: The Experience HD | 1.0.3 | 5/10 | Reaches the dance gameplay; controls not tested | by hand | 5: `_AudioConverterConvertBuffer`, `_copyfile`, … |
| Ninja (Ketchapp) | 1.1.1 | 4/10 | Reaches gameplay | by hand | 142: `_CFStringTrimWhitespace`, `_CFURLCopyPassword`, … |
| Tekken Bowl | 1.0.2 | 4/10 | Reaches gameplay | by hand | 10: `__ZNSs6insertEmmc`, `@selector(disconnect)`, … |
| Alert Meteor 2 | 1.3 | 4/10 | Reaches gameplay (use the turn button on the left to hold it upright) | by hand |  |
| The Simpsons Arcade | 1.1.43 | 4/10 | Reaches gameplay | by hand |  |
| Despicable Me: Minion Mania | 1.1.0 | 4/10 | Reaches the first level | by hand |  |
| Zombie Carnaval | 1.0.0 | 3/10 | Reaches the main menu | by hand | 4: `@selector(hitDispatched:)`, `@selector(localizedRecoverySuggestion)`, … |
| The Karate Kid | 2.0 | 3/10 | Reaches the main menu (use the turn button on the left to hold it upright) | by hand | 2: `@selector(baselineAdjustment)`, `@selector(replaceObjectsInRange:withObjectsFromArray:)` |
| Minecraft – Pocket Edition Lite | 0.1.2 | 3/10 | Reaches the main menu | by hand |  |
| Beyond: Touch | 1.04 | 3/10 | Reaches the main menu | by hand | 40: `_CCKeyDerivationPBKDF`, `_CFStringTransform`, … |
| Tentacles: Enter the Dolphin | 1.1 | 3/10 | Reaches the main menu | by hand | 28: `@selector(adCreative)`, `@selector(adSpace)`, … |
| Geometry Dash Lite | 1.0 | 3/10 | Reaches the main menu | by hand | 24: `_CC_MD4`, `_xmlSaveFile`, … |
| Alpine Racer | 1.0.0 | 3/10 | Reaches the character selection (use the turn button on the left to hold it upright) | by hand |  |
| Sky Gamblers: Air Supremacy | 1.0.1 | 3/10 | Reaches the main menu | by hand | 19: `_getpwuid`, `_glBeginQueryEXT`, … |
| SpongeBob Kart | 1.0 | 3/10 | Reaches the main menu | by hand | 3: `@selector(fileSystemAttributesAtPath:)`, `@selector(italicSystemFontOfSize:)`, … |
| The Sims 3 | 1.0.84 | 3/10 | Reaches the main menu | by hand | 1: `_valloc` |
| Bejeweled 2 | 1.0 | 3/10 | Reaches the main menu | by hand | 2: `__ZNSs5eraseEN9__gnu_cxx17__normal_iteratorIPcSsEES2_`, `_wprintf` |
| Super Hockey | 1.0 | 3/10 | Reaches the main menu | by hand | 1: `@selector(scalesPageToFit)` |
| Candy Ninja 2 | 1.1 | 3/10 | Reaches the main menu | by hand | 14: `@selector(JSONDataRepresentation)`, `@selector(baselineAdjustment)`, … |
| SAS: Zombie Assault 3 | 2.025 | 3/10 | Reaches the loadout menu | by hand | 60: `_MPMediaItemPropertyAlbumArtist`, `_MPMediaItemPropertyComposer`, … |
| Jumping Knights | 1.2.0 | 3/10 | Reaches the main menu | by hand |  |
| Transformers: Dark of the Moon HD (iPad) | 1.0.0 | 3/10 | Reaches the main menu (use the turn button on the left to hold it upright) | by hand | 51: `_CFNetServiceGetDomain`, `_CFNetServiceGetPortNumber`, … |
| Reckless Racing 2 | 1.0.7 | 3/10 | Reaches the profile menu | by hand | 3: `@selector(invalidProductIdentifiers)`, `@selector(products)`, … |
| Trainz Driver | 1.1.4.1 | 3/10 | Reaches the main menu (use the turn button on the left to hold it upright) | by hand | 9: `__ZSt3cin`, `_gcvt`, … |
| Bomberman Touch 2: Volcano Party | 2.0 | 3/10 | Reaches the main menu | by hand | 28: `@selector(completedChallengeScreenClosed)`, `@selector(customLoader:)`, … |
| BMW Sauber F1 Team Racing 09 | 1.0.2 | 3/10 | Reaches the title menu | by hand | 6: `_CGImageGetDecode`, `_CGImageGetRenderingIntent`, … |
| contr2BrothersSupper (IceFish) | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Back to the Future: The Game (iPad) | 1.4.20 | 3/10 | Reaches the episode menu (the Play button shows in Russian) | by hand | 4: `_fopen$DARWIN_EXTSN`, `_getpwuid`, … |
| MotoHeroz | 1.0 | 3/10 | Reaches the main menu | by hand | 10: `_AUGraphClearConnections`, `@selector(invalidProductIdentifiers)`, … |
| SAS: Zombie Assault TD | 1.3 | 3/10 | Reaches the main menu | by hand | 51: `_xmlSaveFile`, `@selector(adMobInfo)`, … |
| Fast & Furious Adrenaline | 1.0.0 | 3/10 | Reaches the race selection | by hand |  |
| Cube Run II | 1.0 | 3/10 | Reaches the menu | by hand |  |
| Glow Hockey | 2.2.4 | 3/10 | Reaches the menu (use the turn button on the left to hold it upright) | by hand |  |
| Galaxy Life: Pocket Adventures (iOS 4 version) | 1.2.7 | 3/10 | Reaches the main menu and options | by hand |  |
| Monsters Run | 1.3.1 | 3/10 | Main menu | by hand | 89: `_CFErrorCreate`, `_UIScrollViewDecelerationRateNormal`, … |
| SpongeBob Bikini Bottom Sports | 1.0 | 3/10 | Main menu | by hand | 4: `@selector(dataAvailable)`, `@selector(dataUnavailable)`, … |
| Kinectimals | 1.1 | 3/10 | Main menu | by hand | 3: `@selector(inputPorts)`, `@selector(serverTrust)`, … |
| Hungry Shark Evolution | 1.0.1 | 3/10 | Main menu | by hand | 30: `@selector(adCreative)`, `@selector(adSpace)`, … |
| LEGO 4+ | 1.0 | 3/10 | Main menu | by hand | 2: `@selector(serverTrust)`, `@selector(useCredential:forAuthenticationChallenge:)` |
| Lost Oddies | 1.0.3 | 3/10 | Main menu | by hand | 55: `__ZNSs4_Rep11_S_max_sizeE`, `@selector(adType)`, … |
| The Dark Knight Rises | 1.0.0 | 3/10 | Main menu (first loading takes about a minute and a half) | by hand | 43: `__ZNKSi6sentrycvbEv`, `__ZNSdD0Ev`, … |
| Battlefield: Bad Company 2 (iPad) | 1.0.2 | 3/10 | Main menu | by hand | 7: `_fwide`, `_h_errno`, … |
| RollerCoaster Tycoon Classic | 1.1.4 | 3/10 | Main menu and expansion shop; slow (about 5 fps) | by hand | 222: `_CFDictionaryApplyFunction`, `_CFDictionaryCreateMutableCopy`, … |
| Voltron: Defender of the Universe | 1.0 | 3/10 | Main menu | by hand |  |
| Bongo Touch | 1.12 | 3/10 | Reaches its title or menus | auto | 15: `@selector(batchNodeInitialization)`, `@selector(controlBot)`, … |
| Men in Black 3 | 1.0.0 | 3/10 | Reaches its title or menus | auto | 50: `_CFReadStreamCreateWithFile`, `_UIPasteboardChangedNotification`, … |
| FINAL FANTASY AGITO | 15.0.0 | 3/10 | Reaches its title or menus | auto | 57: `__ZNSs4_Rep11_S_max_sizeE`, `_environ`, … |
| Hunter Sam 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| FINAL FANTASY DIMENSIONS II | 1.0.1 | 3/10 | Reaches its title or menus | auto | 17: `_class_addProperty`, `_hash_create`, … |
| Gameloft Action Pack | 1.0.0 | 3/10 | Reaches its title or menus | auto | 41: `_AudioFileStreamClose`, `_AudioFileStreamGetProperty`, … |
| Halo Waypoint | 1.2 | 3/10 | Reaches its title or menus | auto | 68: `_ABAddressBookAddRecord`, `_ABAddressBookGetPersonWithRecordID`, … |
| Micro Battles 3 | 1.00.0 | 3/10 | Reaches its title or menus | auto | 33: `_CFAbsoluteTimeGetDayOfWeek`, `_class_addProperty`, … |
| NOVA | 1.1.0 | 3/10 | Reaches its title or menus | auto | 7: `@selector(GetWindow)`, `@selector(hideOpenGLView)`, … |
| SAS 4 | 1.6.1 | 3/10 | Reaches its title or menus | auto | 282: `_CC_MD4`, `_CFURLCreateDataAndPropertiesFromResource`, … |
| SpongeBob: Sponge on the Run | 77 | 3/10 | Reaches its title or menus | auto | 381: `_CGPathCreateCopyByStrokingPath`, `_CVMetalTextureCacheCreate`, … |
| Stick Hero | 1.5 | 3/10 | Reaches its title or menus | auto | 139: `_CFBundleGetDataPointerForName`, `_CFRunLoopPerformBlock`, … |
| Trials Frontier | 1.1.0 | 3/10 | Reaches its title or menus | auto | 45: `_ABAddressBookCopyLocalizedLabel`, `_ABAddressBookCreateWithOptions`, … |
| Zombie Lane 1.4.4 | 1.4.4 | 3/10 | Reaches its title or menus | auto | 83: `_CFArrayContainsValue`, `_CFArrayGetFirstIndexOfValue`, … |
| Asphalt 7: Heat | 1.0.0 | 2/10 | Reaches the title screen (first start takes about a minute) | by hand | 47: `__ZNKSs7compareEmmPKcm`, `__ZNKSt9basic_iosIcSt11char_traitsIcEE4fillEv`, … |
| Iron Man 2 HD (iPad) | 1.0.0 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand | 2: `@selector(initWithContentsOfURL:options:error:)`, `@selector(italicSystemFontOfSize:)` |
| Zombie Infection | 1.0.0 | 2/10 | Reaches the title screen | by hand | 1: `_CFAllocatorGetDefault` |
| Splinter Cell: Conviction | 1.0.0 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand | 2: `@selector(initWithContentsOfURL:options:error:)`, `@selector(italicSystemFontOfSize:)` |
| Crash Bandicoot Nitro Kart 2 | 1.0.4 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand | 3: `_closelog`, `_openlog`, … |
| Death Dome | 0.3.0 | 2/10 | Plays its intro | by hand | 47: `_NSMetadataItemFSNameKey`, `_NSMetadataItemURLKey`, … |
| Shrek Kart | 1.0.7 | 2/10 | Plays its intro movie | by hand | 4: `@selector(GetWindow)`, `@selector(getInputStream:outputStream:)`, … |
| Spider-Man: Total Mayhem | 1.0.1 | 2/10 | Plays its intro movie | by hand | 6: `_CFAllocatorGetDefault`, `__ZNKSbIwSt11char_traitsIwESaIwEE5c_strEv`, … |
| Geometry Wars 3: Dimensions | 1.0.0 | 2/10 | Reaches the title screen | by hand | 92: `_CC_MD4`, `_CFURLCreateDataAndPropertiesFromResource`, … |
| Gangstar: West Coast Hustle | 1.0.3 | 2/10 | Plays its intro movie | by hand |  |
| Battle Sheep | 1.4 | 2/10 | Starts and shows the OpenFeint prompt | by hand | 71: `_ABAddressBookAddRecord`, `_ABAddressBookSave`, … |
| iZombieland | 1.4.9 | 2/10 | Plays its intro | by hand | 5: `_MPVolumeSettingsAlertHide`, `_MPVolumeSettingsAlertIsVisible`, … |
| Transformers: Revenge of the Fallen CyberToy | 1.8.0 | 2/10 | Reaches the title screen | by hand | 2: `_MPMediaItemPropertyGenre`, `_gethostbyaddr` |
| Theme Park | 1.8.2 | 2/10 | Reaches its age check screen | by hand | 41: `_CFArrayContainsValue`, `_CFArrayGetFirstIndexOfValue`, … |
| The Amazing Race | 1337 | 2/10 | Plays its intro movie | by hand | 3: `@selector(continueWithoutCredentialForAuthenticationChallenge:)`, `@selector(serverTrust)`, … |
| Family Feud Decades | 1.0 | 2/10 | Plays its intro movie | by hand |  |
| Tony Hawk's Pro Skater 2 | 1.2.1 | 2/10 | Plays its intro movie | by hand |  |
| LEGO Juniors Quest | 2.0.0.3 | 2/10 | Reaches the title screen | by hand | 98: `_AVCaptureSessionPreset1920x1080`, `_UIAccessibilityTraitAllowsDirectInteraction`, … |
| PAC-MAN (iPad) | 1.0.2 | 2/10 | Reaches the title screen | by hand | 7: `_CFURLCopyHostName`, `__ZNSi10_M_extractIyEERSiRT_`, … |
| Real Soccer 2010 | 1.1.0 | 2/10 | Plays its intro | by hand | 2: `@selector(UIImageToGameImageBuffer:piGameImageLenght:pUIImage:)`, `@selector(terminate)` |
| Splatterhouse | 1.1.0 | 2/10 | Plays its intro (use the turn button on the left to hold it upright) | by hand | 15: `@selector(achievementResetResult:)`, `@selector(achievementSubmitted:error:)`, … |
| N.O.V.A. 2 | 1.0.0 | 2/10 | Plays its intro cutscene | by hand | 16: `_CFAllocatorGetDefault`, `__ZNSdD0Ev`, … |
| Final Fantasy II | 1.0.0 | 2/10 | Reaches the title screen | by hand | 2: `_AudioConverterConvertBuffer`, `_ExtAudioFileTell` |
| Rally-X Rumble | 1.2.0 | 2/10 | Reaches the title screen | by hand | 10: `@selector(appdv_proxyForJson)`, `@selector(disconnect)`, … |
| Inspector Gadget Lite | 1.0.0 | 2/10 | Reaches the language selection (use the turn button on the left to hold it upright) | by hand |  |
| Ferrari GT: Evolution | 1.1.0 | 2/10 | Plays its intro movie | by hand |  |
| Pong World | 1.2 | 2/10 | Plays its intro comic | by hand | 45: `_CFURLCopyPassword`, `_CFURLCopyUserName`, … |
| SpongeBob JellyFish Jam | 3.0 | 2/10 | Reaches the language menu | by hand | 2: `@selector(movePath:toPath:handler:)`, `@selector(products)` |
| Bomberman Dojo | 1.0.1 | 2/10 | Plays its intro story | by hand | 32: `@selector(automaticallyRequestAuthenticationWithToken:)`, `@selector(bragAboutAchievement:overridePrepopulatedText:overrideOriginalMessage:)`, … |
| Max Payne Mobile | 1.0.1 | 2/10 | Plays its intro | by hand | 4: `@selector(fileCreationDate)`, `@selector(proxyForJson)`, … |
| The Game of Life | 1.0.0 | 2/10 | Reaches the language and sound setup | by hand | 9: `_CFNetServiceGetDomain`, `_CFNetServiceGetPortNumber`, … |
| Arcane Stones | 1.0 | 2/10 | Reaches the title screen | by hand | 21: `@selector(actions)`, `@selector(backgroundFilters)`, … |
| SpongeBob Tickler Lite | 1.20 | 2/10 | Reaches its start screen | by hand |  |
| Jurassic Park Builder | 1.0 | 2/10 | Reaches the title screen | by hand | 29: `_ABAddressBookGetPersonWithRecordID`, `_ABPersonCopyImageDataWithFormat`, … |
| The Walking Dead | 1.0.59 | 2/10 | Reaches the title screen | by hand | 4: `_fopen$DARWIN_EXTSN`, `_getpwuid`, … |
| Invaders HD (iPad) | 1.0.1 | 2/10 | Starts; the game screen shows behind an OpenFeint welcome panel that draws incompletely | by hand | 27: `@selector(completedChallengeScreenClosed)`, `@selector(customLoader:)`, … |
| Call of Duty: Black Ops Zombies | 1.3.1 | 2/10 | Title screen | by hand | 66: `_ABAddressBookAddRecord`, `_ABAddressBookGetPersonWithRecordID`, … |
| The Idolm@ster Mobile i | 1.4.1 | 2/10 | Title screen | by hand | 17: `@selector(availableImageDataCVPixelFormatTypes)`, `@selector(continueWithoutCredentialForAuthenticationChallenge:)`, … |
| Bravoman: Binja Bash! | 1.01 | 2/10 | Plays its intro comic | by hand | 81: `_NSMetadataItemFSContentChangeDateKey`, `_NSMetadataItemFSNameKey`, … |
| Final Fantasy VI | 1.0.1 | 2/10 | Title screen | by hand | 17: `_NSStrokeColorAttributeName`, `@selector(boundingRectWithSize:options:attributes:context:)`, … |
| Jump Fever | 1.6.1 | 2/10 | Age entry screen | by hand | 433: `_AVAudioSessionPortBuiltInMic`, `_AVAudioSessionPortHeadsetMic`, … |
| Time Crisis 2nd Strike HD (iPad) | 1.4.0 | 2/10 | Upgrade notice, then plays its intro movie | by hand | 11: `_DNSServiceBrowse`, `_DNSServiceProcessResult`, … |
| 007 Pack | 1.0 | 2/10 | Stays on its first screen | auto |  |
| 1 vs 100 | 1.1.1 | 2/10 | Black screen | auto |  |
| Assassin's Creed 2 Experience | 1.0 | 2/10 | Stays on its first screen | auto | 4: `@selector(continueWithoutCredentialForAuthenticationChallenge:)`, `@selector(dateWithNaturalLanguageString:)`, … |
| Call of Duty: Black Ops Zombies 1.0.0 | 1.0.0 | 2/10 | Black screen | auto | 60: `_ABAddressBookAddRecord`, `_ABAddressBookGetPersonWithRecordID`, … |
| Circus Atari | 1.4.0 | 2/10 | Stays on its first screen | auto | 59: `__ZNKSt9basic_iosIcSt11char_traitsIcEE4fillEv`, `@selector(ErrorMessage)`, … |
| Victory Day | 1.2.7 | 2/10 | Stays on its first screen | auto |  |
| Theme Park 1.7.2 | 1.7.2 | 2/10 | Stays on its first screen | auto | 85: `_ABAddressBookAddRecord`, `_ABAddressBookSave`, … |
| Transformers: Alliance 2 | 1.0 | 2/10 | Stays on its first screen | auto | 3: `_htmlCreateMemoryParserCtxt`, `_htmlFreeParserCtxt`, … |
| Transformers: Alliance 3 | 1.0 | 2/10 | Stays on its first screen | auto | 3: `_htmlCreateMemoryParserCtxt`, `_htmlFreeParserCtxt`, … |
| Transformers: Defiance 1 | 1.0 | 2/10 | Stays on its first screen | auto | 3: `_htmlCreateMemoryParserCtxt`, `_htmlFreeParserCtxt`, … |
| Galaxy Squad | 1.0 | 2/10 | Stays on its first screen | auto | 10: `@selector(alertLaunchImage)`, `@selector(magneticHeading)`, … |
| Bomb Squad | 1.1 | 2/10 | Black screen | auto | 20: `@selector(cancelAuthenticationChallenge:)`, `@selector(completedChallengeScreenClosed)`, … |
| MicroDJ | 1.2 | 2/10 | Not run yet: loads, 56 features not implemented (_ABAddressBookAddRecord, _ABAddressBookSave, _ExtAudioFileTell and 53 more) | auto | 56: `_ABAddressBookAddRecord`, `_ABAddressBookSave`, … |
| Call of Mini™ Zombies 2 | 1.0 | 2/10 | Black screen | auto | 13: `_UITrackingRunLoopMode`, `__ZNSoC2Ev`, … |
| ZombiU | 1.1.1 | 2/10 | Stays on its first screen | auto | 50: `_AVMakeRectWithAspectRatioInsideRect`, `_CATransform3DGetAffineTransform`, … |
| Ice Age | 1.13.911 | 2/10 | Freezes after its first screens | auto | 475: `_ABAddressBookCreateWithOptions`, `_ABAddressBookGetPersonWithRecordID`, … |
| Mafia Wars 1.4 | 1.4 | 2/10 | Stays on its first screen | auto | 32: `_ABGroupCopyArrayOfAllMembers`, `_ABPersonCopyLocalizedPropertyName`, … |
| DRAGON QUEST II | 1.0.5 | 2/10 | Stays on its first screen | auto | 13: `_class_addProperty`, `_hash_create`, … |
| Fruit Ninja HD | 1.3 | 2/10 | Stays on its first screen | auto | 38: `__ZNSs5eraseEN9__gnu_cxx17__normal_iteratorIPcSsEES2_`, `_fdopen`, … |
| Garfield's Wild Ride | 1.0.0 | 2/10 | Black screen | auto | 14: `_UIScrollViewDecelerationRateNormal`, `_UITrackingRunLoopMode`, … |
| Gun Bros. | 1.0.0 | 2/10 | Black screen | auto | 34: `_CATransform3DMakeAffineTransform`, `_CFStringGetSystemEncoding`, … |
| Indestructible | 0.1.0 | 2/10 | Stays on its first screen | auto | 20: `@selector(HandleUpdate:)`, `@selector(adCreative)`, … |
| Island Tribe 2 | 1.055 | 2/10 | Black screen | auto | 26: `___vsprintf_chk`, `_fdopen`, … |
| MAPPY by NAMCO | 1.0.0 | 2/10 | Stays on its first screen | auto | 16: `@selector(TWconnectionFinished:)`, `@selector(TWimageReceived:forRequest:)`, … |
| MicroPool | 1.0 | 2/10 | Stays on its first screen | auto | 1: `_NSCopyObject` |
| SAS 3 | 1.3.5 | 2/10 | Stays on its first screen | auto | 18: `_NSDetailedErrorsKey`, `_UIApplicationLaunchOptionsLocationKey`, … |
| Tony Hawk | 1.0.0 | 2/10 | Stays on its first screen | auto | 173: `_CFArrayAppendArray`, `_CFArrayContainsValue`, … |
| Galaxy Life: Pocket Adventures | 35.1 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand |  |
| FarmVille | 2.01 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 184: `_ABRecordCopyCompositeName`, `_NSDefaultMallocZone`, … |
| Mafia Wars | 1.73 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 38: `_ABGroupCopyArrayOfAllMembers`, `_ABPersonCopyLocalizedPropertyName`, … |
| CityVille Hometown | 1.035.14141 | 1/10 | Starts, then stops at its "connection lost" screen (online-only game) | by hand | 54: `_ABRecordCopyCompositeName`, `@selector(ErrorMessage)`, … |
| The Sims FreePlay | 1.0.1 | 1/10 | Starts, then stops at its "unable to connect" screen (online-only game) | by hand | 50: `__ZNSolsEPKv`, `__ZStlsIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_St5_Setw`, … |
| Minion Rush | 1.0.0 | 1/10 | Starts, then stops at its "no internet connection" screen (downloads its content online) | by hand | 109: `_CAST_ecb_encrypt`, `_CFErrorCreate`, … |
| Assassin's Creed Memories | 1.0 | 1/10 | Starts, then stops at its "unable to connect to server" alert (online-only game) | by hand | 84: `_ABAddressBookCopyLocalizedLabel`, `_ABAddressBookCreateWithOptions`, … |
| RollerCoaster Tycoon 4 Mobile | 1.1.1 | 1/10 | Starts, then stops at its "connection error" screen (online-only game) | by hand | 134: `_CFArrayContainsValue`, `_CFArrayGetFirstIndexOfValue`, … |
| Vector for iPhone | 1.0.3 | 1/10 | Stops: constant MPMoviePlayerNowPlayingMovieDidChangeNotification not implemented | auto | 85: `MPMoviePlayerNowPlayingMovieDidChangeNotification`, `_ABAddressBookAddRecord`, … |
| Story Game | 1.4 | 1/10 | Not run yet: loads, may stop: 4 core functions not implemented (_NSShadowAttributeName, _NSURLLocalizedNameKey, _NSURLLocalizedTypeDescriptionKey and 1 more) | auto | 122: `_CLLocationCoordinate2DMake`, `_NSShadowAttributeName`, … |
| StormBorn | 4.39.109 | 1/10 | Not run yet: loads, may stop: 9 core functions not implemented (_CFBundleGetDataPointerForName, _NSShadowAttributeName, _UIAccessibilityTraitImage and 6 more) | auto | 485: `_AVPlayerItemPlaybackStalledNotification`, `_CFBundleGetDataPointerForName`, … |
| Ava's Quest | 1.2 | 1/10 | Stops: -[NSMutableDictionary foregroundCheck:] not implemented | auto | 143: `-[NSMutableDictionary foregroundCheck:]`, `__ZNSs4_Rep11_S_max_sizeE`, … |
| Playhouse | 1.2.0 | 1/10 | Not run yet: loads, may stop: 13 core functions not implemented (_CFPreferencesSetMultiple, _CFStreamCreateBoundPair, _CGColorSpaceCreateWithName and 10 more) | auto | 332: `_AVPlayerItemPlaybackStalledNotification`, `_CFPreferencesSetMultiple`, … |
| Spooky Pop | 0.2.10 | 1/10 | Needs its online service | auto | 114: `_ACFacebookAppIdKey`, `_ACFacebookAudienceEveryone`, … |
| TheBotSquad | 1.1.0 | 1/10 | Stops: -[AVPlayerLayer setPlayer:] not implemented | auto | 38: `-[AVPlayerLayer setPlayer:]`, `__ZNSs4_Rep11_S_max_sizeE`, … |
| Darkness Reborn | 1.3.7 | 1/10 | Not run yet: loads, may stop: 21 core functions not implemented (_CFPropertyListCreateDeepCopy, _CGImageSourceCopyPropertiesAtIndex, _CGImageSourceCreateThumbnailAtIndex and 18 more) | auto | 401: `_ABAddressBookCreateWithOptions`, `_ABAddressBookGetAuthorizationStatus`, … |
| Guitar Hero | 1.0.0 | 1/10 | Stops: Core Data model /var/mobile/Applications/A1B2C3D4-0000-4000-8000-A9910E5C0DE5/GHAspen.app/… | auto | 332: `_ExtAudioFileWrapAudioFileID`, `_MPMediaItemPropertyLastPlayedDate`, … |
| Epic Run | 1.0.0 | 1/10 | Stops: sqlite3_vfs_register() not implemented | auto | 431: `_CFArrayContainsValue`, `_CFArrayGetFirstIndexOfValue`, … |
| Streaker Run | 1.7.3 | 1/10 | Not run yet: loads, may stop: 3 core functions not implemented (_CFSetCreateMutable, _CFURLCopyPassword, _CFURLCopyUserName) | auto | 111: `_CFSetCreateMutable`, `_CFURLCopyPassword`, … |
| 太鼓の達人 | 1.1.0 | 1/10 | Stops: exit code 1 | auto | 1: `@selector(useCredential:forAuthenticationChallenge:)` |
| Wipeout 2 | 1.0.2 | 1/10 | Stops: -[NSURLConnection currentRequest] not implemented | auto | 115: `-[NSURLConnection currentRequest]`, `_CFArrayContainsValue`, … |
| Asphalt 9: Legends | 0.2.9 | 0/10 | Crashes at start: terminate called after throwing an instance of 'std::bad_cast' | auto | 630: `_ABAddressBookRequestAccessWithCompletion`, `_AVMakeRectWithAspectRatioInsideRect`, … |
| BMW Motorsport Magazine | 1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Bloons TD Battles | 1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Bubble Birds HD 2.0 | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Call of Duty | 1.4.1 | 0/10 | Crashes at start: -[UICollectionView initWithFrame:collectionViewLayout:] not implemented | auto | 332: `-[UICollectionView initWithFrame:collectionViewLayout:]`, `_ACFacebookAppIdKey`, … |
| Real Racing GTI | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Kingdoms | 1.0.4 | 0/10 | Crashes at start: kqueue() not implemented | auto | 230: `_ABAddressBookCreateWithOptions`, `_ABAddressBookRequestAccessWithCompletion`, … |
| James Bond: World of Espionage | 0.1.0 | 0/10 | Crashes at start: FETCH_UNMAPPED | auto | 459: `_AVCaptureSessionPreset1920x1080`, `_CFArrayContainsValue`, … |
| Rabbids Big Bang | 1.0.1 | 0/10 | Crashes at start: sqlite3_vfs_register() not implemented | auto | 132: `_CC_MD4`, `_CFDateCreate`, … |
| Beatbox | 1.0.1 | 0/10 | Crashes at start: READ_UNMAPPED | auto | 134: `_AVMediaTypeText`, `_CFBundleGetBundleWithIdentifier`, … |
| WATCH_DOGS Live | 1.0.4 | 0/10 | Encrypted (FairPlay) | auto |  |
| FarmVille 2: Country Escape | 1.5.46 | 0/10 | Encrypted (FairPlay) | auto |  |
| FF1 | 1.0.4 | 0/10 | 64-bit only | auto |  |
| FINAL FANTASY Ⅸ | 1.4.9 | 0/10 | Encrypted (FairPlay) | auto |  |
| Galaga Wars | 2.2.3 | 0/10 | Crashes at start: Objective-C class WCSession is not implemented (the app called +[WCSession isSupported]) | auto | 497: `_AVCaptureSessionPreset1920x1080`, `_CFAutorelease`, … |
| Game of Thrones - A Telltale Games Series | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Geometry Dash Meltdown | 1.00 | 0/10 | Crashes at start: +[NSLayoutConstraint constraintWithItem:attribute:relatedBy:toItem:attribute:mul… not implemented | auto | 217: `+[NSLayoutConstraint constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:]`, `_CFRunLoopPerformBlock`, … |
| Ghost Recon Network (featuring GunSmith) | 1.2 | 0/10 | Encrypted (FairPlay) | auto |  |
| Tom Clancy's H.A.W.X | 1.1.3 | 0/10 | Crashes at start: READ_UNMAPPED | auto | 3: `@selector(getInputStream:outputStream:)`, `@selector(initWithContentsOfURL:options:error:)`, … |
| Jurassic Park | 4.9.0 | 0/10 | Crashes at start: guest heap exhausted allocating 0x4175a000 bytes | auto | 284: `_ABAddressBookCreateWithOptions`, `_ABAddressBookGetAuthorizationStatus`, … |
| McDonald's | 5.5.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Micro Machines | 1.0.0 | 0/10 | Missing: MCBrowserViewController, MCNearbyServiceAdvertiser, MCPeerID and 3 more | auto |  |
| Minecraft: Pocket Edition | 0.16.1 | 0/10 | Missing: TCUILaunchDelegate, TCUIManager, XBLCll and 5 more | auto |  |
| Monster Life - Collect and battle cute mini monsters! | 1.1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Mr. Robot:1.51exfiltrati0n.ipa | 1.0.6 | 0/10 | Draws nothing in 65 s | auto | 292: `_AVCaptureSessionPreset1920x1080`, `_AVMediaTypeSubtitle`, … |
| NCIS: Hidden Crimes | 2.0.6 | 0/10 | Encrypted (FairPlay) | auto |  |
| Snoopy's Town | 4.3.8 | 0/10 | 64-bit only | auto |  |
| Pinball Arcade | 3.2.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| RabbidsAppisodes | 1.18 | 0/10 | 64-bit only | auto |  |
| Rayman | 4.0 | 0/10 | 64-bit only | auto |  |
| Rider | 1.2.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| SAS 4 1.9 | 1.9 | 0/10 | Crashes at start: cannot block on @synchronized from a nested guest call on a secondary thread | auto | 289: `_CC_MD4`, `_CFURLCreateDataAndPropertiesFromResource`, … |
| Street Racing | 1.72 | 0/10 | Encrypted (FairPlay) | auto |  |
| Geometry Dash SubZero | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Talking Tom & Ben News for iPad | 1.0.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Talking Tom Cat 2 for iPad | 4.7 | 0/10 | Encrypted (FairPlay) | auto |  |
| Terraria | 1.0 | 0/10 | Crashes at start: ZNSt13basic_filebufIcSt11char_traitsIcEEC1Ev() not implemented | auto | 34: `__ZNKSbIwSt11char_traitsIwESaIwEE16find_last_not_ofEPKwmm`, `__ZNKSbIwSt11char_traitsIwESaIwEE17find_first_not_ofEPKwmm`, … |
| Valiant Hearts: The Great War | 1.0.2 | 0/10 | Crashes at start: WRITE_UNMAPPED | auto | 197: `_AudioFileCreateWithURL`, `_AudioFileSetProperty`, … |
| Watch_Dogs Companion: ctOS Mobile | 1.3 | 0/10 | Crashes at start: READ_UNMAPPED | auto | 67: `_CFHTTPMessageAppendBytes`, `_CFHTTPMessageCopyBody`, … |
| スパロボDD | 4.10.1 | 0/10 | 64-bit only | auto |  |

Online features such as leaderboards, ads and in-app purchases act as if the device had no internet connection.

A game that is not listed may still work. If you try one, a [bug report](../../issues) with the result helps a lot, whether it works or not.
