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
| Ninja (Ketchapp) | 1.1.1 | 4/10 | Reaches gameplay | by hand | 129: `_NSStrokeColorAttributeName`, `_NSStrokeWidthAttributeName`, … |
| Tekken Bowl | 1.0.2 | 4/10 | Reaches gameplay | by hand | 9: `__ZNSs6insertEmmc`, `@selector(expectedPlayerCount)`, … |
| Alert Meteor 2 | 1.3 | 4/10 | Reaches gameplay (use the turn button on the left to hold it upright) | by hand |  |
| The Simpsons Arcade | 1.1.43 | 4/10 | Reaches gameplay | by hand |  |
| Despicable Me: Minion Mania | 1.1.0 | 4/10 | Reaches the first level | by hand |  |
| Zombie Carnaval | 1.0.0 | 3/10 | Reaches the main menu | by hand | 3: `@selector(hitDispatched:)`, `@selector(parseData:bufferLength:)`, … |
| The Karate Kid | 2.0 | 3/10 | Reaches the main menu (use the turn button on the left to hold it upright) | by hand |  |
| Minecraft – Pocket Edition Lite | 0.1.2 | 3/10 | Reaches the main menu | by hand |  |
| Beyond: Touch | 1.04 | 3/10 | Reaches the main menu | by hand | 18: `_CCKeyDerivationPBKDF`, `_SecTrustSetPolicies`, … |
| Tentacles: Enter the Dolphin | 1.1 | 3/10 | Reaches the main menu | by hand | 23: `@selector(adCreative)`, `@selector(adSpace)`, … |
| Geometry Dash Lite | 1.0 | 3/10 | Reaches the main menu | by hand | 20: `_xmlSaveFile`, `@selector(familyNames)`, … |
| Alpine Racer | 1.0.0 | 3/10 | Reaches the character selection (use the turn button on the left to hold it upright) | by hand |  |
| Sky Gamblers: Air Supremacy | 1.0.1 | 3/10 | Reaches the main menu | by hand | 18: `_glBeginQueryEXT`, `_glDeleteQueriesEXT`, … |
| SpongeBob Kart | 1.0 | 3/10 | Reaches the main menu | by hand | 2: `@selector(fileSystemAttributesAtPath:)`, `@selector(useCredential:forAuthenticationChallenge:)` |
| The Sims 3 | 1.0.84 | 3/10 | Reaches the main menu | by hand |  |
| Bejeweled 2 | 1.0 | 3/10 | Reaches the main menu | by hand | 1: `__ZNSs5eraseEN9__gnu_cxx17__normal_iteratorIPcSsEES2_` |
| Super Hockey | 1.0 | 3/10 | Reaches the main menu | by hand | 1: `@selector(scalesPageToFit)` |
| Candy Ninja 2 | 1.1 | 3/10 | Reaches the main menu | by hand | 12: `@selector(JSONDataRepresentation)`, `@selector(contentsAreFlipped)`, … |
| SAS: Zombie Assault 3 | 2.025 | 3/10 | Reaches the loadout menu | by hand | 53: `_umask`, `@selector(adContentSize)`, … |
| Jumping Knights | 1.2.0 | 3/10 | Reaches the main menu | by hand |  |
| Transformers: Dark of the Moon HD (iPad) | 1.0.0 | 3/10 | Reaches the main menu (use the turn button on the left to hold it upright) | by hand | 43: `_CFNetServiceGetDomain`, `_CFNetServiceGetPortNumber`, … |
| Reckless Racing 2 | 1.0.7 | 3/10 | Reaches the profile menu | by hand | 3: `@selector(invalidProductIdentifiers)`, `@selector(products)`, … |
| Trainz Driver | 1.1.4.1 | 3/10 | Reaches the main menu (use the turn button on the left to hold it upright) | by hand | 8: `__ZSt3cin`, `_gcvt`, … |
| Bomberman Touch 2: Volcano Party | 2.0 | 3/10 | Reaches the main menu | by hand | 23: `@selector(completedChallengeScreenClosed)`, `@selector(customLoader:)`, … |
| BMW Sauber F1 Team Racing 09 | 1.0.2 | 3/10 | Reaches the title menu | by hand | 6: `_CGImageGetDecode`, `_CGImageGetRenderingIntent`, … |
| contr2BrothersSupper (IceFish) | 1.0 | 3/10 | Reaches the main menu | by hand |  |
| Back to the Future: The Game (iPad) | 1.4.20 | 3/10 | Reaches the episode menu (the Play button shows in Russian) | by hand | 1: `@selector(products)` |
| MotoHeroz | 1.0 | 3/10 | Reaches the main menu | by hand | 9: `_AUGraphClearConnections`, `@selector(invalidProductIdentifiers)`, … |
| SAS: Zombie Assault TD | 1.3 | 3/10 | Reaches the main menu | by hand | 46: `_xmlSaveFile`, `@selector(adMobInfo)`, … |
| Fast & Furious Adrenaline | 1.0.0 | 3/10 | Reaches the race selection | by hand |  |
| Cube Run II | 1.0 | 3/10 | Reaches the menu | by hand |  |
| Glow Hockey | 2.2.4 | 3/10 | Reaches the menu (use the turn button on the left to hold it upright) | by hand |  |
| Galaxy Life: Pocket Adventures (iOS 4 version) | 1.2.7 | 3/10 | Reaches the main menu and options | by hand |  |
| Monsters Run | 1.3.1 | 3/10 | Main menu | by hand | 80: `_CFErrorCreate`, `_UIScrollViewDecelerationRateNormal`, … |
| SpongeBob Bikini Bottom Sports | 1.0 | 3/10 | Main menu | by hand | 4: `@selector(dataAvailable)`, `@selector(dataUnavailable)`, … |
| Kinectimals | 1.1 | 3/10 | Main menu | by hand | 3: `@selector(inputPorts)`, `@selector(serverTrust)`, … |
| Hungry Shark Evolution | 1.0.1 | 3/10 | Main menu | by hand | 25: `@selector(adCreative)`, `@selector(adSpace)`, … |
| LEGO 4+ | 1.0 | 3/10 | Main menu | by hand | 2: `@selector(serverTrust)`, `@selector(useCredential:forAuthenticationChallenge:)` |
| Lost Oddies | 1.0.3 | 3/10 | Main menu | by hand | 43: `@selector(adType)`, `@selector(assetTrack)`, … |
| The Dark Knight Rises | 1.0.0 | 3/10 | Main menu (first loading takes about a minute and a half) | by hand | 38: `__ZNKSi6sentrycvbEv`, `__ZNSdD0Ev`, … |
| Battlefield: Bad Company 2 (iPad) | 1.0.2 | 3/10 | Main menu | by hand | 6: `_fwide`, `_h_errno`, … |
| RollerCoaster Tycoon Classic | 1.1.4 | 3/10 | Main menu and expansion shop; slow (about 5 fps) | by hand | 187: `_NSMetadataUbiquitousItemDownloadingStatusCurrent`, `_NSMetadataUbiquitousItemDownloadingStatusKey`, … |
| Voltron: Defender of the Universe | 1.0 | 3/10 | Main menu | by hand |  |
| Vector for iPhone | 1.0.3 | 3/10 | Reaches its title or menus | auto | 55: `_ABMultiValueReplaceLabelAtIndex`, `_ABMultiValueReplaceValueAtIndex`, … |
| Story Game | 1.4 | 3/10 | Reaches its title or menus | auto | 117: `_CLLocationCoordinate2DMake`, `_NSShadowAttributeName`, … |
| Bongo Touch | 1.12 | 3/10 | Reaches its title or menus | auto | 14: `@selector(batchNodeInitialization)`, `@selector(controlBot)`, … |
| Men in Black 3 | 1.0.0 | 3/10 | Reaches its title or menus | auto | 48: `_CFReadStreamCreateWithFile`, `_UIPasteboardChangedNotification`, … |
| James Bond: World of Espionage | 0.1.0 | 3/10 | Reaches its title or menus | auto | 413: `_AVCaptureSessionPreset1920x1080`, `_CFStringTokenizerAdvanceToNextToken`, … |
| StormBorn | 4.39.109 | 3/10 | Reaches its title or menus | auto | 465: `_CFBundleGetDataPointerForName`, `_CMAudioFormatDescriptionGetRichestDecodableFormat`, … |
| Ava's Quest | 1.2 | 3/10 | Reaches its title or menus | auto | 98: `@selector(adType)`, `@selector(addPlayersToMatch:)`, … |
| FINAL FANTASY AGITO | 15.0.0 | 3/10 | Reaches its title or menus | auto | 44: `_kSecMatchItemList`, `@selector(adType)`, … |
| Rabbids Big Bang | 1.0.1 | 3/10 | Reaches its title or menus | auto | 84: `_SecIdentityCopyCertificate`, `_htmlReadFile`, … |
| TheBotSquad | 1.1.0 | 3/10 | Reaches its title or menus | auto | 23: `@selector(allowsAirPlayVideo)`, `@selector(allowsExternalPlayback)`, … |
| Hunter Sam 2 | 1.0 | 3/10 | Reaches its title or menus | auto |  |
| Mafia Wars 1.4 | 1.4 | 3/10 | Reaches its title or menus | auto | 23: `_ABGroupCopyArrayOfAllMembers`, `_ABPersonCopyLocalizedPropertyName`, … |
| DRAGON QUEST II | 1.0.5 | 3/10 | Reaches its title or menus | auto | 7: `_objc_initializeClassPair`, `_objc_readClassPair`, … |
| FINAL FANTASY DIMENSIONS II | 1.0.1 | 3/10 | Reaches its title or menus | auto | 10: `_iscntrl`, `_isgraph`, … |
| Gameloft Action Pack | 1.0.0 | 3/10 | Reaches its title or menus | auto | 29: `__ZNKSbIwSt11char_traitsIwESaIwEE12find_last_ofEwm`, `__ZNKSbIwSt11char_traitsIwESaIwEE13find_first_ofEwm`, … |
| Halo Waypoint | 1.2 | 3/10 | Reaches its title or menus | auto | 45: `_ABMultiValueCopyArrayOfAllValues`, `_ABMultiValueGetIdentifierAtIndex`, … |
| Micro Battles 3 | 1.00.0 | 3/10 | Reaches its title or menus | auto | 29: `_CFAbsoluteTimeGetDayOfWeek`, `_objc_initializeClassPair`, … |
| NOVA | 1.1.0 | 3/10 | Reaches its title or menus | auto | 5: `@selector(GetWindow)`, `@selector(hideOpenGLView)`, … |
| SAS 4 | 1.6.1 | 3/10 | Reaches its title or menus | auto | 226: `_CFURLCreateDataAndPropertiesFromResource`, `_CTRadioAccessTechnologyGPRS`, … |
| SAS 4 1.9 | 1.9 | 3/10 | Reaches its title or menus | auto | 220: `_CFURLCreateDataAndPropertiesFromResource`, `_CTRadioAccessTechnologyGPRS`, … |
| SpongeBob: Sponge on the Run | 77 | 3/10 | Reaches its title or menus | auto | 338: `_CGPathCreateCopyByStrokingPath`, `_CVMetalTextureCacheCreate`, … |
| Stick Hero | 1.5 | 3/10 | Reaches its title or menus | auto | 113: `_CFBundleGetDataPointerForName`, `_MPMoviePlayerReadyForDisplayDidChangeNotification`, … |
| Streaker Run | 1.7.3 | 3/10 | Reaches its title or menus | auto | 101: `_kSecClassCertificate`, `_kSecClassIdentity`, … |
| Terraria | 1.0 | 3/10 | Reaches its title or menus | auto | 28: `__ZNKSbIwSt11char_traitsIwESaIwEE16find_last_not_ofEPKwmm`, `__ZNKSbIwSt11char_traitsIwESaIwEE17find_first_not_ofEPKwmm`, … |
| Trials Frontier | 1.1.0 | 3/10 | Reaches its title or menus | auto | 37: `_ABAddressBookCopyLocalizedLabel`, `_ACFacebookAppIdKey`, … |
| Zombie Lane 1.4.4 | 1.4.4 | 3/10 | Reaches its title or menus | auto | 69: `_NSURLLocalizedTypeDescriptionKey`, `_getattrlist`, … |
| Wipeout 2 | 1.0.2 | 3/10 | Reaches its title or menus | auto | 91: `_DNSServiceProcessResult`, `_DNSServiceQueryRecord`, … |
| RoboCop™ | 1.0.2 | 3/10 | Reaches its title or menus | auto | 113: `_DNSServiceProcessResult`, `_DNSServiceQueryRecord`, … |
| Asphalt 7: Heat | 1.0.0 | 2/10 | Reaches the title screen (first start takes about a minute) | by hand | 41: `__ZNKSs7compareEmmPKcm`, `__ZNKSt9basic_iosIcSt11char_traitsIcEE6narrowEcc`, … |
| Iron Man 2 HD (iPad) | 1.0.0 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand |  |
| Zombie Infection | 1.0.0 | 2/10 | Reaches the title screen | by hand |  |
| Splinter Cell: Conviction | 1.0.0 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand |  |
| Crash Bandicoot Nitro Kart 2 | 1.0.4 | 2/10 | Reaches the title screen (use the turn button on the left to hold it upright) | by hand | 3: `_closelog`, `_openlog`, … |
| Shrek Kart | 1.0.7 | 2/10 | Plays its intro movie | by hand | 4: `@selector(GetWindow)`, `@selector(getInputStream:outputStream:)`, … |
| Spider-Man: Total Mayhem | 1.0.1 | 2/10 | Plays its intro movie | by hand | 4: `__ZNKSbIwSt11char_traitsIwESaIwEE5c_strEv`, `__ZStlsIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_St5_Setw`, … |
| Geometry Wars 3: Dimensions | 1.0.0 | 2/10 | Reaches the title screen | by hand | 59: `_CFURLCreateDataAndPropertiesFromResource`, `_SecIdentityCopyCertificate`, … |
| Gangstar: West Coast Hustle | 1.0.3 | 2/10 | Plays its intro movie | by hand |  |
| Battle Sheep | 1.4 | 2/10 | Starts and shows the OpenFeint prompt | by hand | 46: `_kABPersonBirthdayProperty`, `_kABPersonDepartmentProperty`, … |
| Transformers: Revenge of the Fallen CyberToy | 1.8.0 | 2/10 | Reaches the title screen | by hand |  |
| Theme Park | 1.8.2 | 2/10 | Reaches its age check screen | by hand | 33: `_malloc_zone_statistics`, `_objc_initializeClassPair`, … |
| The Amazing Race | 1337 | 2/10 | Plays its intro movie | by hand | 3: `@selector(continueWithoutCredentialForAuthenticationChallenge:)`, `@selector(serverTrust)`, … |
| Family Feud Decades | 1.0 | 2/10 | Plays its intro movie | by hand |  |
| Tony Hawk's Pro Skater 2 | 1.2.1 | 2/10 | Plays its intro movie | by hand |  |
| LEGO Juniors Quest | 2.0.0.3 | 2/10 | Reaches the title screen | by hand | 79: `_AVCaptureSessionPreset1920x1080`, `_glBeginQuery`, … |
| PAC-MAN (iPad) | 1.0.2 | 2/10 | Reaches the title screen | by hand | 7: `_CFURLCopyHostName`, `__ZNSi10_M_extractIyEERSiRT_`, … |
| Real Soccer 2010 | 1.1.0 | 2/10 | Plays its intro | by hand | 2: `@selector(UIImageToGameImageBuffer:piGameImageLenght:pUIImage:)`, `@selector(terminate)` |
| Splatterhouse | 1.1.0 | 2/10 | Plays its intro (use the turn button on the left to hold it upright) | by hand | 13: `@selector(achievementResetResult:)`, `@selector(achievementSubmitted:error:)`, … |
| N.O.V.A. 2 | 1.0.0 | 2/10 | Plays its intro cutscene | by hand | 14: `__ZNSdD0Ev`, `__ZNSdD1Ev`, … |
| Final Fantasy II | 1.0.0 | 2/10 | Reaches the title screen | by hand | 2: `_AudioConverterConvertBuffer`, `_ExtAudioFileTell` |
| Rally-X Rumble | 1.2.0 | 2/10 | Reaches the title screen | by hand | 9: `@selector(appdv_proxyForJson)`, `@selector(dismiss)`, … |
| Inspector Gadget Lite | 1.0.0 | 2/10 | Reaches the language selection (use the turn button on the left to hold it upright) | by hand |  |
| Ferrari GT: Evolution | 1.1.0 | 2/10 | Plays its intro movie | by hand |  |
| Pong World | 1.2 | 2/10 | Plays its intro comic | by hand | 31: `@selector(JSONDataRepresentation)`, `@selector(adViewForSlotNamed:delegate:refreshInterval:)`, … |
| SpongeBob JellyFish Jam | 3.0 | 2/10 | Reaches the language menu | by hand | 2: `@selector(movePath:toPath:handler:)`, `@selector(products)` |
| Bomberman Dojo | 1.0.1 | 2/10 | Plays its intro story | by hand | 27: `@selector(automaticallyRequestAuthenticationWithToken:)`, `@selector(bragAboutAchievement:overridePrepopulatedText:overrideOriginalMessage:)`, … |
| Max Payne Mobile | 1.0.1 | 2/10 | Plays its intro | by hand | 4: `@selector(fileCreationDate)`, `@selector(proxyForJson)`, … |
| The Game of Life | 1.0.0 | 2/10 | Reaches the language and sound setup | by hand | 7: `_CFNetServiceGetDomain`, `_CFNetServiceGetPortNumber`, … |
| Arcane Stones | 1.0 | 2/10 | Reaches the title screen | by hand | 21: `@selector(actions)`, `@selector(backgroundFilters)`, … |
| SpongeBob Tickler Lite | 1.20 | 2/10 | Reaches its start screen | by hand |  |
| Jurassic Park Builder | 1.0 | 2/10 | Reaches the title screen | by hand | 25: `_ABPersonCopyImageDataWithFormat`, `_ABRecordCopyCompositeName`, … |
| The Walking Dead | 1.0.59 | 2/10 | Reaches the title screen | by hand | 1: `@selector(products)` |
| Invaders HD (iPad) | 1.0.1 | 2/10 | Starts; the game screen shows behind an OpenFeint welcome panel that draws incompletely | by hand | 22: `@selector(completedChallengeScreenClosed)`, `@selector(customLoader:)`, … |
| Call of Duty: Black Ops Zombies | 1.3.1 | 2/10 | Title screen | by hand | 42: `_ABMultiValueReplaceValueAtIndex`, `_ABRecordRemoveValue`, … |
| The Idolm@ster Mobile i | 1.4.1 | 2/10 | Title screen | by hand | 17: `@selector(availableImageDataCVPixelFormatTypes)`, `@selector(continueWithoutCredentialForAuthenticationChallenge:)`, … |
| Bravoman: Binja Bash! | 1.01 | 2/10 | Plays its intro comic | by hand | 60: `_NSMetadataUbiquitousItemIsDownloadedKey`, `_NSURLIsUbiquitousItemKey`, … |
| Final Fantasy VI | 1.0.1 | 2/10 | Title screen | by hand | 9: `_NSStrokeColorAttributeName`, `@selector(boundingRectWithSize:options:attributes:context:)`, … |
| Jump Fever | 1.6.1 | 2/10 | Age entry screen | by hand | 368: `_AVAudioSessionPortHeadsetMic`, `_AVMakeRectWithAspectRatioInsideRect`, … |
| Time Crisis 2nd Strike HD (iPad) | 1.4.0 | 2/10 | Upgrade notice, then plays its intro movie | by hand | 11: `_DNSServiceBrowse`, `_DNSServiceProcessResult`, … |
| Death Dome | 0.3.0 | 2/10 | Black screen | auto | 33: `@selector(GetDeviceToken)`, `@selector(adMarvelObfuscateUDID)`, … |
| 007 Pack | 1.0 | 2/10 | Stays on its first screen | auto |  |
| 1 vs 100 | 1.1.1 | 2/10 | Black screen | auto |  |
| Assassin's Creed 2 Experience | 1.0 | 2/10 | Stays on its first screen | auto | 4: `@selector(continueWithoutCredentialForAuthenticationChallenge:)`, `@selector(dateWithNaturalLanguageString:)`, … |
| Call of Duty: Black Ops Zombies 1.0.0 | 1.0.0 | 2/10 | Black screen | auto | 36: `_ABMultiValueReplaceValueAtIndex`, `_ABRecordRemoveValue`, … |
| Circus Atari | 1.4.0 | 2/10 | Stays on its first screen | auto | 50: `@selector(ErrorMessage)`, `@selector(ErrorMessage:)`, … |
| Victory Day | 1.2.7 | 2/10 | Stays on its first screen | auto |  |
| Theme Park 1.7.2 | 1.7.2 | 2/10 | Stays on its first screen | auto | 69: `_CFErrorCreate`, `_UIScrollViewDecelerationRateNormal`, … |
| Transformers: Alliance 2 | 1.0 | 2/10 | Stays on its first screen | auto | 3: `_htmlCreateMemoryParserCtxt`, `_htmlFreeParserCtxt`, … |
| Transformers: Alliance 3 | 1.0 | 2/10 | Stays on its first screen | auto | 3: `_htmlCreateMemoryParserCtxt`, `_htmlFreeParserCtxt`, … |
| Transformers: Defiance 1 | 1.0 | 2/10 | Stays on its first screen | auto | 3: `_htmlCreateMemoryParserCtxt`, `_htmlFreeParserCtxt`, … |
| Galaxy Squad | 1.0 | 2/10 | Stays on its first screen | auto | 6: `@selector(magneticHeading)`, `@selector(maxRange)`, … |
| Bomb Squad | 1.1 | 2/10 | Stays on its first screen | auto | 15: `@selector(cancelAuthenticationChallenge:)`, `@selector(completedChallengeScreenClosed)`, … |
| MicroDJ | 1.2 | 2/10 | Stays on its first screen | auto | 36: `_ExtAudioFileTell`, `_kABPersonBirthdayProperty`, … |
| Call of Mini™ Zombies 2 | 1.0 | 2/10 | Black screen | auto | 7: `__ZNSoC2Ev`, `@selector(magneticHeading)`, … |
| ZombiU | 1.1.1 | 2/10 | Stays on its first screen | auto | 35: `_AVMakeRectWithAspectRatioInsideRect`, `_CATransform3DGetAffineTransform`, … |
| Ice Age | 1.13.911 | 2/10 | Freezes after its first screens | auto | 408: `_ABPersonCopyImageDataWithFormat`, `_AVAudioSessionPortHeadsetMic`, … |
| Darkness Reborn | 1.3.7 | 2/10 | Stays on its first screen | auto | 379: `_ABPersonCopyImageDataWithFormat`, `_AVCaptureSessionPreset1920x1080`, … |
| Fruit Ninja HD | 1.3 | 2/10 | Stays on its first screen | auto | 32: `__ZNSs5eraseEN9__gnu_cxx17__normal_iteratorIPcSsEES2_`, `_umask`, … |
| Galaga Wars | 2.2.3 | 2/10 | Black screen | auto | 423: `_AVCaptureSessionPreset1920x1080`, `_CFAutorelease`, … |
| Garfield's Wild Ride | 1.0.0 | 2/10 | Black screen | auto | 12: `_UIScrollViewDecelerationRateNormal`, `@selector(currencyCode)`, … |
| Gun Bros. | 1.0.0 | 2/10 | Black screen | auto | 30: `_CATransform3DMakeAffineTransform`, `_CFStringGetSystemEncoding`, … |
| Indestructible | 0.1.0 | 2/10 | Stays on its first screen | auto | 16: `@selector(HandleUpdate:)`, `@selector(adCreative)`, … |
| Island Tribe 2 | 1.055 | 2/10 | Freezes after its first screens | auto | 24: `___vsprintf_chk`, `@selector(ErrorMessage)`, … |
| Jurassic Park | 4.9.0 | 2/10 | Stays on its first screen | auto | 230: `_ABPersonCopyImageDataWithFormat`, `_ABRecordCopyCompositeName`, … |
| Epic Run | 1.0.0 | 2/10 | Freezes after its first screens | auto | 366: `_CFNetworkExecuteProxyAutoConfigurationURL`, `_CTRadioAccessTechnologyCDMA1x`, … |
| MAPPY by NAMCO | 1.0.0 | 2/10 | Stays on its first screen | auto | 16: `@selector(TWconnectionFinished:)`, `@selector(TWimageReceived:forRequest:)`, … |
| MicroPool | 1.0 | 2/10 | Stays on its first screen | auto | 1: `_NSCopyObject` |
| SAS 3 | 1.3.5 | 2/10 | Stays on its first screen | auto | 17: `_NSDetailedErrorsKey`, `_UIApplicationLaunchOptionsLocationKey`, … |
| Tony Hawk | 1.0.0 | 2/10 | Stays on its first screen | auto | 129: `_CFArrayAppendArray`, `_CFDataDeleteBytes`, … |
| Galaxy Life: Pocket Adventures | 35.1 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand |  |
| FarmVille | 2.01 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 180: `_ABRecordCopyCompositeName`, `_NSDefaultMallocZone`, … |
| Mafia Wars | 1.73 | 1/10 | Starts, then stops at its "internet connection required" screen (online-only game) | by hand | 26: `_ABGroupCopyArrayOfAllMembers`, `_ABPersonCopyLocalizedPropertyName`, … |
| CityVille Hometown | 1.035.14141 | 1/10 | Starts, then stops at its "connection lost" screen (online-only game) | by hand | 49: `_ABRecordCopyCompositeName`, `@selector(ErrorMessage)`, … |
| The Sims FreePlay | 1.0.1 | 1/10 | Starts, then stops at its "unable to connect" screen (online-only game) | by hand | 48: `__ZNSolsEPKv`, `__ZStlsIcSt11char_traitsIcEERSt13basic_ostreamIT_T0_ES6_St5_Setw`, … |
| Minion Rush | 1.0.0 | 1/10 | Starts, then stops at its "no internet connection" screen (downloads its content online) | by hand | 94: `_CAST_ecb_encrypt`, `_CFErrorCreate`, … |
| Assassin's Creed Memories | 1.0 | 1/10 | Starts, then stops at its "unable to connect to server" alert (online-only game) | by hand | 65: `_ABAddressBookCopyLocalizedLabel`, `_ACFacebookAppIdKey`, … |
| RollerCoaster Tycoon 4 Mobile | 1.1.1 | 1/10 | Starts, then stops at its "connection error" screen (online-only game) | by hand | 112: `_DNSServiceNATPortMappingCreate`, `_DNSServiceProcessResult`, … |
| iZombieland | 1.4.9 | 1/10 | Stops: READ_UNMAPPED | auto | 4: `_MPVolumeSettingsAlertHide`, `_MPVolumeSettingsAlertIsVisible`, … |
| Spooky Pop | 0.2.10 | 1/10 | Needs its online service | auto | 96: `_ACFacebookAppIdKey`, `_ACFacebookAudienceEveryone`, … |
| Guitar Hero | 1.0.0 | 1/10 | Stops: Core Data model /var/mobile/Applications/A1B2C3D4-0000-4000-8000-A9910E5C0DE5/GHAspen.app/… | auto | 332: `_ExtAudioFileWrapAudioFileID`, `_MPMediaItemPropertyLastPlayedDate`, … |
| Micro Machines | 1.0.0 | 1/10 | Stops: -[NSLayoutConstraint initWithCoder:] not implemented | auto | 328: `-[NSLayoutConstraint initWithCoder:]`, `_AudioSessionGetPropertySize`, … |
| 太鼓の達人 | 1.1.0 | 1/10 | Stops: exit code 1 | auto | 1: `@selector(useCredential:forAuthenticationChallenge:)` |
| Watch_Dogs Companion: ctOS Mobile | 1.3 | 1/10 | Stops: host_get_clock_service() not implemented | auto | 41: `__ZNSi6ignoreEi`, `_clock_get_time`, … |
| Asphalt 9: Legends | 0.2.9 | 0/10 | Crashes at start: memory fault (access of 8192 bytes) | auto | 562: `_AVMakeRectWithAspectRatioInsideRect`, `_AVPlayerItemFailedToPlayToEndTimeErrorKey`, … |
| BMW Motorsport Magazine | 1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Bloons TD Battles | 1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Bubble Birds HD 2.0 | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Call of Duty | 1.4.1 | 0/10 | Crashes at start: -[UICollectionView initWithFrame:collectionViewLayout:] not implemented | auto | 292: `-[UICollectionView initWithFrame:collectionViewLayout:]`, `_ACFacebookAppIdKey`, … |
| Real Racing GTI | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Kingdoms | 1.0.4 | 0/10 | Crashes at start: kqueue() not implemented | auto | 193: `_CTRadioAccessTechnologyCDMA1x`, `_CTRadioAccessTechnologyCDMAEVDORev0`, … |
| Playhouse | 1.2.0 | 0/10 | Crashes at start: +[NSLayoutConstraint constraintWithItem:attribute:relatedBy:toItem:attribute:mul… not implemented | auto | 321: `+[NSLayoutConstraint constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:]`, `_CFPreferencesSetMultiple`, … |
| Beatbox | 1.0.1 | 0/10 | Crashes at start: READ_UNMAPPED | auto | 103: `_AVMediaTypeText`, `_CFBundleGetBundleWithIdentifier`, … |
| WATCH_DOGS Live | 1.0.4 | 0/10 | Encrypted (FairPlay) | auto |  |
| FarmVille 2: Country Escape | 1.5.46 | 0/10 | Encrypted (FairPlay) | auto |  |
| FF1 | 1.0.4 | 0/10 | 64-bit only | auto |  |
| FINAL FANTASY Ⅸ | 1.4.9 | 0/10 | Encrypted (FairPlay) | auto |  |
| Game of Thrones - A Telltale Games Series | 1.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Geometry Dash Meltdown | 1.00 | 0/10 | Crashes at start: +[NSLayoutConstraint constraintWithItem:attribute:relatedBy:toItem:attribute:mul… not implemented | auto | 190: `+[NSLayoutConstraint constraintWithItem:attribute:relatedBy:toItem:attribute:multiplier:constant:]`, `_CGAffineTransformEqualToTransform`, … |
| Ghost Recon Network (featuring GunSmith) | 1.2 | 0/10 | Encrypted (FairPlay) | auto |  |
| Tom Clancy's H.A.W.X | 1.1.3 | 0/10 | Crashes at start: READ_UNMAPPED | auto | 1: `@selector(getInputStream:outputStream:)` |
| McDonald's | 5.5.0 | 0/10 | Encrypted (FairPlay) | auto |  |
| Minecraft: Pocket Edition | 0.16.1 | 0/10 | Missing: TCUILaunchDelegate, TCUIManager, XBLCll and 5 more | auto |  |
| Monster Life - Collect and battle cute mini monsters! | 1.1.1 | 0/10 | Encrypted (FairPlay) | auto |  |
| Mr. Robot:1.51exfiltrati0n.ipa | 1.0.6 | 0/10 | Draws nothing in 65 s | auto | 258: `_AVCaptureSessionPreset1920x1080`, `_AVMediaTypeSubtitle`, … |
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
| Valiant Hearts: The Great War | 1.0.2 | 0/10 | Crashes at start: WRITE_UNMAPPED | auto | 156: `_AudioFileCreateWithURL`, `_AudioFileSetProperty`, … |
| スパロボDD | 4.10.1 | 0/10 | 64-bit only | auto |  |

Online features such as leaderboards, ads and in-app purchases act as if the device had no internet connection.

A game that is not listed may still work. If you try one, a [bug report](../../issues) with the result helps a lot, whether it works or not.
