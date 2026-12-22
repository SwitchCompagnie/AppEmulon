use crate::frameworks::DataFn;
use crate::HostFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;
use super::cfbase::string_cell;
use super::cfbase::int_cell;
use super::cfbase::zero_block;

fn failing_url_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSErrorFailingURLStringKey")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSErrorFailingURLStringKey", failing_url_key),
    ("_NSFileSystemSize", fs_size),
    ("_NSFileSystemFreeSize", fs_free),
    ("_NSFoundationVersionNumber", foundation_version),
    ("__objc_empty_cache", objc_empty),
    ("__objc_empty_vtable", objc_empty),
    ("_UIEdgeInsetsZero", edge_insets_zero),
    ("_UIOffsetZero", offset_zero),
    ("_UIWindowLevelNormal", window_level_normal),
    ("_AVAudioSessionInterruptionNotification", s_av_interruption),
    ("_AVAudioSessionInterruptionOptionKey", s_av_interruption_option),
    ("_AVAudioSessionInterruptionTypeKey", s_av_interruption_type),
    ("_AVAudioSessionPortBuiltInSpeaker", s_av_port_speaker),
    ("_AVAudioSessionPortHeadphones", s_av_port_headphones),
    ("_AVLayerVideoGravityResizeAspect", s_av_gravity_aspect),
    ("_AVPlayerItemDidPlayToEndTimeNotification", s_av_did_play_to_end),
    ("_AVPlayerItemPlaybackStalledNotification", s_av_playback_stalled),
    ("_NSFileCreationDate", s_file_creation_date),
    ("_NSFilePosixPermissions", s_file_posix),
    ("_NSFontAttributeName", s_font_attr),
    ("_NSForegroundColorAttributeName", s_fg_color_attr),
    ("_kCFNumberFormatterCurrencyGroupingSeparator", c_kcfnumberformattercurrencygroupingseparator),
    ("_kCFNumberFormatterCurrencySymbol", c_kcfnumberformattercurrencysymbol),
    ("_kCFNumberFormatterDecimalSeparator", c_kcfnumberformatterdecimalseparator),
    ("_kCFNumberFormatterGroupingSeparator", c_kcfnumberformattergroupingseparator),
    ("_kCFNumberFormatterGroupingSize", c_kcfnumberformattergroupingsize),
    ("_kCFNumberFormatterMaxFractionDigits", c_kcfnumberformattermaxfractiondigits),
    ("_kCFNumberFormatterMinFractionDigits", c_kcfnumberformatterminfractiondigits),
    ("_kCFNumberFormatterMinIntegerDigits", c_kcfnumberformatterminintegerdigits),
    ("_kCFNumberFormatterMinusSign", c_kcfnumberformatterminussign),
    ("_kCFNumberFormatterNegativePrefix", c_kcfnumberformatternegativeprefix),
    ("_kCFNumberFormatterNegativeSuffix", c_kcfnumberformatternegativesuffix),
    ("_kCFNumberFormatterPositivePrefix", c_kcfnumberformatterpositiveprefix),
    ("_kCFNumberFormatterPositiveSuffix", c_kcfnumberformatterpositivesuffix),
    ("_kCFNumberFormatterRoundingIncrement", c_kcfnumberformatterroundingincrement),
    ("_kCFNumberFormatterSecondaryGroupingSize", c_kcfnumberformattersecondarygroupingsize),
    ("_kCFNumberFormatterUseGroupingSeparator", c_kcfnumberformatterusegroupingseparator),
    ("_kCFNumberFormatterZeroSymbol", c_kcfnumberformatterzerosymbol),
    ("_kCFNumberFormatterInternationalCurrencySymbol", c_kcfnumberformatterinternationalcurrencysymbol),
    ("_PHImageResultRequestIDKey", c_phimageresultrequestidkey),
    ("_PHImageManagerMaximumSize", c_phimagemanagermaximumsize),
    ("_kABPersonInstantMessageServiceAIM", c_kabpersoninstantmessageserviceaim),
    ("_kABPersonInstantMessageServiceICQ", c_kabpersoninstantmessageserviceicq),
    ("_kABPersonInstantMessageServiceJabber", c_kabpersoninstantmessageservicejabber),
    ("_kABPersonInstantMessageServiceMSN", c_kabpersoninstantmessageservicemsn),
    ("_kABPersonInstantMessageServiceYahoo", c_kabpersoninstantmessageserviceyahoo),
    ("_NSURLUbiquitousItemDownloadingStatusKey", c_nsurlubiquitousitemdownloadingstatuskey),
    ("_NSURLUbiquitousItemDownloadingStatusNotDownloaded", c_nsurlubiquitousitemdownloadingstatusnotdownloaded),
    ("_kCGImagePropertyPixelWidth", c_kcgimagepropertypixelwidth),
    ("_kCGImagePropertyPixelHeight", c_kcgimagepropertypixelheight),
    ("_kCGImagePropertyGIFDictionary", c_kcgimagepropertygifdictionary),
    ("_kCGImagePropertyGIFDelayTime", c_kcgimagepropertygifdelaytime),
    ("_kCGImagePropertyGIFUnclampedDelayTime", c_kcgimagepropertygifunclampeddelaytime),
    ("_kCGImageSourceThumbnailMaxPixelSize", c_kcgimagesourcethumbnailmaxpixelsize),
    ("_kCGImageSourceCreateThumbnailFromImageAlways", c_kcgimagesourcecreatethumbnailfromimagealways),
    ("_kCGImageSourceCreateThumbnailWithTransform", c_kcgimagesourcecreatethumbnailwithtransform),
    ("_kCFStreamPropertyAppendToFile", c_kcfstreampropertyappendtofile),
    ("_kCFStreamPropertySSLPeerTrust", c_kcfstreampropertysslpeertrust),
    ("_kUTTypeUTF8PlainText", c_kuttypeutf8plaintext),
    ("_kUTTypeVideo", c_kuttypevideo),
    ("_UIContentSizeCategoryMedium", c_uicontentsizecategorymedium),
    ("_UIContentSizeCategorySmall", c_uicontentsizecategorysmall),
    ("_UIPasteboardChangedNotification", c_uipasteboardchangednotification),
    ("_UIPasteboardChangedTypesAddedKey", c_uipasteboardchangedtypesaddedkey),
    ("_AVMediaTypeText", c_avmediatypetext),
    ("_AVMediaTypeSubtitle", c_avmediatypesubtitle),
    ("_NSThreadWillExitNotification", c_nsthreadwillexitnotification),
    ("_kCFNumberFormatterCurrencyCode", c_kcfnumberformattercurrencycode),
    ("_kCFNumberFormatterCurrencyDecimalSeparator", c_kcfnumberformattercurrencydecimalseparator),
    ("_kCFDateFormatterStandaloneMonthSymbols", c_kcfdateformatterstandalonemonthsymbols),
    ("_kCFDateFormatterVeryShortStandaloneWeekdaySymbols", c_kcfdateformatterveryshortstandaloneweekdaysymbols),
    ("_NSURLPathKey", c_nsurlpathkey),
    ("_NSURLSessionDownloadTaskResumeData", c_nsurlsessiondownloadtaskresumedata),
    ("_kCAFillModeBackwards", c_kcafillmodebackwards),
    ("_AVFoundationErrorDomain", c_avfoundationerrordomain),
    ("_NSLocaleVariantCode", c_nslocalevariantcode),
    ("_UIApplicationOpenSettingsURLString", c_uiapplicationopensettingsurlstring),
    ("_NSKeyValueChangeIndexesKey", c_nskeyvaluechangeindexeskey),
    ("_NSManagedObjectContextObjectsDidChangeNotification", c_nsmanagedobjectcontextobjectsdidchangenotification),
    ("_NSManagedObjectContextWillSaveNotification", c_nsmanagedobjectcontextwillsavenotification),
    ("_UIImagePickerControllerReferenceURL", c_uiimagepickercontrollerreferenceurl),
    ("_MPMediaItemPropertyPlayCount", c_mpmediaitempropertyplaycount),
    ("_MPMediaItemPropertyLastPlayedDate", c_mpmediaitempropertylastplayeddate),
    ("_UIApplicationLaunchOptionsNewsstandDownloadsKey", c_uiapplicationlaunchoptionsnewsstanddownloadskey),
    ("_NSDocumentTypeDocumentAttribute", c_nsdocumenttypedocumentattribute),
    ("_NSHTMLTextDocumentType", c_nshtmltextdocumenttype),
    ("_NSPlainTextDocumentType", c_nsplaintextdocumenttype),
    ("_NSRTFTextDocumentType", c_nsrtftextdocumenttype),
    ("_NSRTFDTextDocumentType", c_nsrtfdtextdocumenttype),
    ("_NSCharacterEncodingDocumentAttribute", c_nscharacterencodingdocumentattribute),
    ("_NSDefaultAttributesDocumentAttribute", c_nsdefaultattributesdocumentattribute),
    ("_NSBackgroundColorAttributeName", c_nsbackgroundcolorattributename),
    ("_UIApplicationBackgroundRefreshStatusDidChangeNotification", c_uiapplicationbackgroundrefreshstatusdidchangenotification),
    ("_kCVImageBufferYCbCrMatrixKey", c_kcvimagebufferycbcrmatrixkey),
    ("_kCVImageBufferYCbCrMatrix_ITU_R_601_4", c_kcvimagebufferycbcrmatrix_itu_r_601_4),
    ("_kCMSampleAttachmentKey_DisplayImmediately", c_kcmsampleattachmentkey_displayimmediately),
    ("_kCMSampleAttachmentKey_DoNotDisplay", c_kcmsampleattachmentkey_donotdisplay),
    ("_kCMSampleAttachmentKey_IsDependedOnByOthers", c_kcmsampleattachmentkey_isdependedonbyothers),
    ("_UIActivityTypeAddToReadingList", c_uiactivitytypeaddtoreadinglist),
    ("_UIActivityTypePostToFlickr", c_uiactivitytypeposttoflickr),
    ("_UIActivityTypePostToVimeo", c_uiactivitytypeposttovimeo),
    ("_UIActivityTypePostToTencentWeibo", c_uiactivitytypeposttotencentweibo),
    ("_UIAccessibilityTraitNone", c_uiaccessibilitytraitnone),
    ("_UIAccessibilityTraitImage", c_uiaccessibilitytraitimage),
    ("_UIAccessibilityTraitSelected", c_uiaccessibilitytraitselected),
    ("_UIAccessibilityTraitStaticText", c_uiaccessibilitytraitstatictext),
    ("_UIAccessibilityTraitStartsMediaSession", c_uiaccessibilitytraitstartsmediasession),
    ("_UIAccessibilityScreenChangedNotification", c_uiaccessibilityscreenchangednotification),
    ("_UIAccessibilityLayoutChangedNotification", c_uiaccessibilitylayoutchangednotification),
    ("_UIAccessibilityAnnouncementNotification", c_uiaccessibilityannouncementnotification),
    ("_UIContentSizeCategoryExtraSmall", c_uicontentsizecategoryextrasmall),
    ("_UIContentSizeCategoryLarge", c_uicontentsizecategorylarge),
    ("_UIContentSizeCategoryExtraLarge", c_uicontentsizecategoryextralarge),
    ("_UIContentSizeCategoryExtraExtraLarge", c_uicontentsizecategoryextraextralarge),
    ("_UIContentSizeCategoryExtraExtraExtraLarge", c_uicontentsizecategoryextraextraextralarge),
    ("_UIContentSizeCategoryAccessibilityMedium", c_uicontentsizecategoryaccessibilitymedium),
    ("_UIContentSizeCategoryAccessibilityLarge", c_uicontentsizecategoryaccessibilitylarge),
    ("_UIContentSizeCategoryAccessibilityExtraLarge", c_uicontentsizecategoryaccessibilityextralarge),
    ("_UIContentSizeCategoryAccessibilityExtraExtraLarge", c_uicontentsizecategoryaccessibilityextraextralarge),
    ("_UIContentSizeCategoryAccessibilityExtraExtraExtraLarge", c_uicontentsizecategoryaccessibilityextraextraextralarge),
    ("_UIContentSizeCategoryDidChangeNotification", c_uicontentsizecategorydidchangenotification),
    ("_NSMetadataUbiquitousItemDownloadingStatusCurrent", c_nsmetadataubiquitousitemdownloadingstatuscurrent),
    ("_NSMetadataUbiquitousItemDownloadingStatusKey", c_nsmetadataubiquitousitemdownloadingstatuskey),
    ("_NSMetadataUbiquitousItemIsDownloadingKey", c_nsmetadataubiquitousitemisdownloadingkey),
    ("_NSMetadataUbiquitousItemIsUploadedKey", c_nsmetadataubiquitousitemisuploadedkey),
    ("_NSMetadataUbiquitousItemIsUploadingKey", c_nsmetadataubiquitousitemisuploadingkey),
    ("_NSSystemClockDidChangeNotification", c_nssystemclockdidchangenotification),
    ("_UICollectionElementKindSectionHeader", c_uicollectionelementkindsectionheader),
    ("_kCALineCapRound", c_kcalinecapround),
    ("_kCALineJoinMiter", c_kcalinejoinmiter),
    ("_kCALineJoinBevel", c_kcalinejoinbevel),
    ("_UIActivityTypeAirDrop", c_uiactivitytypeairdrop),
    ("_NSURLIsUbiquitousItemKey", c_nsurlisubiquitousitemkey),
    ("_NSMetadataUbiquitousItemIsDownloadedKey", c_nsmetadataubiquitousitemisdownloadedkey),
    ("_AVPlayerItemNewErrorLogEntryNotification", c_avplayeritemnewerrorlogentrynotification),
    ("_MPMediaItemPropertyAlbumTrackCount", c_mpmediaitempropertyalbumtrackcount),
    ("_MPMediaItemPropertyAlbumTrackNumber", c_mpmediaitempropertyalbumtracknumber),
    ("_MPMediaItemPropertyDiscCount", c_mpmediaitempropertydisccount),
    ("_MPMediaItemPropertyDiscNumber", c_mpmediaitempropertydiscnumber),
    ("_MPMediaItemPropertyIsCompilation", c_mpmediaitempropertyiscompilation),
    ("_MPMediaItemPropertyLyrics", c_mpmediaitempropertylyrics),
    ("_NSStrikethroughStyleAttributeName", c_nsstrikethroughstyleattributename),
    ("_NSXMLParserErrorDomain", c_nsxmlparsererrordomain),
    ("___NSArray0__", empty_array_singleton),
    ("_WKWebsiteDataTypeCookies", s_wk_cookies),
    ("_WKWebsiteDataTypeDiskCache", s_wk_disk_cache),
    ("_WKWebsiteDataTypeMemoryCache", s_wk_memory_cache),
    ("_WKWebsiteDataTypeLocalStorage", s_wk_local_storage),
    ("_WKWebsiteDataTypeSessionStorage", s_wk_session_storage),
    ("_kCMFormatDescriptionExtension_Depth", s_cm_extension_depth),
    ("_NSUnderlineStyleAttributeName", s_underline_style_attr),
    ("_NSStrokeWidthAttributeName", s_stroke_width_attr),
    ("_UIApplicationUserDidTakeScreenshotNotification", s_app_screenshot),
    ("_NSURLSessionTransferSizeUnknown", url_session_size_unknown),
    ("_NSParagraphStyleAttributeName", s_paragraph_attr),
    ("_NSLocaleIdentifier", s_locale_identifier),
    ("_NSURLErrorFailingURLStringErrorKey", s_url_failing_string),
    ("_NSURLErrorFailingURLErrorKey", s_url_failing_url),
    ("_UIAccessibilityTraitAllowsDirectInteraction", trait_direct_interaction),
    ("_NSURLErrorKey", s_url_error_key),
    ("_NSURLIsDirectoryKey", s_url_is_directory),
    ("_NSURLIsExcludedFromBackupKey", s_url_excluded_backup),
    ("_NSURLNameKey", s_url_name),
    ("_NSFileHandleNotificationFileHandleItem", s_fh_file_handle_item),
    ("_NSFileHandleNotificationDataItem", s_fh_data_item),
    ("_NSFileHandleConnectionAcceptedNotification", s_fh_connection_accepted),
    ("_NSFileHandleReadToEndOfFileCompletionNotification", s_fh_read_to_end),
    ("_NSFileHandleReadCompletionNotification", s_fh_read_completion),
    ("_NSFileHandleDataAvailableNotification", s_fh_data_available),
    ("_NSURLLocalizedNameKey", s_url_localized_name),
    ("_NSURLParentDirectoryURLKey", s_url_parent),
    ("_NSURLIsRegularFileKey", s_url_is_regular),
    ("_NSURLFileSizeKey", s_url_file_size),
    ("_NSURLTotalFileSizeKey", s_url_total_file_size),
    ("_NSURLFileAllocatedSizeKey", s_url_allocated_size),
    ("_NSURLTotalFileAllocatedSizeKey", s_url_total_allocated_size),
    ("_NSURLCreationDateKey", s_url_creation_date),
    ("_NSURLContentModificationDateKey", s_url_modification_date),
    ("_NSURLContentAccessDateKey", s_url_access_date),
    ("_NSURLAttributeModificationDateKey", s_url_attribute_date),
    ("_NSURLIsSymbolicLinkKey", s_url_is_symlink),
    ("_NSURLIsHiddenKey", s_url_is_hidden),
    ("_NSURLIsReadableKey", s_url_is_readable),
    ("_NSURLIsWritableKey", s_url_is_writable),
    ("_NSURLFileResourceTypeKey", s_url_resource_type),
    ("_NSURLFileResourceTypeDirectory", s_url_type_directory),
    ("_NSURLFileResourceTypeRegular", s_url_type_regular),
    ("_SKStoreProductParameterITunesItemIdentifier", s_sk_item_id),
    ("_SKStoreProductParameterAffiliateToken", s_sk_affiliate_token),
    ("_SKStoreProductParameterCampaignToken", s_sk_campaign_token),
    ("_SKStoreProductParameterProviderToken", s_sk_provider_token),
    ("_AVPlayerItemFailedToPlayToEndTimeErrorKey", s_av_failed_to_end_error),
    ("_UIAccessibilityTraitNotEnabled", trait_not_enabled),
    ("_UIAccessibilityTraitUpdatesFrequently", trait_updates_frequently),
    ("_UIApplicationDidChangeStatusBarFrameNotification", s_app_status_frame_changed),
    ("_UITrackingRunLoopMode", s_ui_tracking_mode),
    ("_UIApplicationDidChangeStatusBarOrientationNotification", s_app_status_orientation_changed),
    ("_UIApplicationDidReceiveMemoryWarningNotification", s_app_memory_warning),
    ("_UIApplicationLaunchOptionsSourceApplicationKey", s_launch_source_app),
    ("_UIApplicationLaunchOptionsURLKey", s_launch_url),
    ("_UIApplicationLaunchOptionsUserActivityDictionaryKey", s_launch_user_activity_dictionary),
    ("_UIApplicationLaunchOptionsUserActivityKey", s_launch_user_activity),
    ("_NSUserActivityTypeBrowsingWeb", s_user_activity_browsing_web),
    ("_UIApplicationProtectedDataDidBecomeAvailable", s_protected_available),
    ("_UIApplicationProtectedDataWillBecomeUnavailable", s_protected_unavailable),
    ("_UIApplicationSignificantTimeChangeNotification", s_significant_time),
    ("_UIApplicationStatusBarFrameUserInfoKey", s_status_frame_key),
    ("_UIApplicationWillChangeStatusBarFrameNotification", s_status_frame_will),
    ("_UIApplicationWillChangeStatusBarOrientationNotification", s_status_orientation_will),
    ("_UIDeviceBatteryLevelDidChangeNotification", s_battery_level),
    ("_UIDeviceBatteryStateDidChangeNotification", s_battery_state),
    ("_UIDeviceProximityStateDidChangeNotification", s_proximity),
    ("_UIKeyboardDidChangeFrameNotification", s_kb_did_change_frame),
    ("_UIKeyboardWillChangeFrameNotification", s_kb_will_change_frame),
    ("_UITableViewSelectionDidChangeNotification", s_table_selection),
    ("_UIWindowDidBecomeKeyNotification", s_window_key),
    ("_UIWindowDidBecomeVisibleNotification", s_window_visible),
    ("_UIWindowDidResignKeyNotification", s_window_resign),
    ("_kCAFillModeBoth", s_fill_both),
    ("_kCAFillModeForwards", s_fill_forwards),
    ("_kCAFillModeRemoved", s_fill_removed),
    ("_kCAGravityResize", s_gravity_resize),
    ("_kCAFilterLinear", s_filter_linear),
    ("_kCAFilterNearest", s_filter_nearest),
    ("_kCAFilterTrilinear", s_filter_trilinear),
    ("_kCAGravityResizeAspect", s_gravity_resize_aspect),
    ("_kCAGravityResizeAspectFill", s_gravity_resize_aspect_fill),
    ("_kCAGravityCenter", s_gravity_center),
    ("_kCAGravityTop", s_gravity_top),
    ("_kCAGravityBottom", s_gravity_bottom),
    ("_kCAGravityLeft", s_gravity_left),
    ("_kCAGravityRight", s_gravity_right),
    ("_kCAGravityTopLeft", s_gravity_top_left),
    ("_kCAGravityTopRight", s_gravity_top_right),
    ("_kCAGravityBottomLeft", s_gravity_bottom_left),
    ("_kCAGravityBottomRight", s_gravity_bottom_right),
    ("_AVAudioSessionRouteChangeNotification", s_route_change),
    ("_AVAudioSessionRouteChangeReasonKey", s_route_change_reason),
    ("_AVAudioSessionSilenceSecondaryAudioHintNotification", s_silence_secondary),
    ("_MPMovieSourceTypeAvailableNotification", s_movie_source_type),
    ("_AVMediaTypeAudio", s_av_media_audio),
    ("_AVMediaTypeVideo", s_av_media_video),
    ("_kCTFontAttributeName", s_ct_font_attr),
    ("_kCTForegroundColorAttributeName", s_ct_fg_color_attr),
    ("_kCTLigatureAttributeName", s_ct_ligature_attr),
    ("_kCTStrokeColorAttributeName", s_ct_stroke_color_attr),
    ("_kCTStrokeWidthAttributeName", s_ct_stroke_width_attr),
    ("_NSUndefinedKeyException", s_undefined_key_exception),
    ("_AVFormatIDKey", s_av_format_id),
    ("_AVSampleRateKey", s_av_sample_rate),
    ("_AVNumberOfChannelsKey", s_av_channels),
    ("_AVLinearPCMBitDepthKey", s_av_pcm_bits),
    ("_AVLinearPCMIsBigEndianKey", s_av_pcm_big),
    ("_AVLinearPCMIsFloatKey", s_av_pcm_float),
    ("_AVLinearPCMIsNonInterleaved", s_av_pcm_non_interleaved),
    ("_AVEncoderAudioQualityKey", s_av_quality),
    ("_AVEncoderBitRateKey", s_av_bit_rate),
    ("_AVEncoderBitRatePerChannelKey", s_av_bit_rate_per_channel),
    ("_AVEncoderBitDepthHintKey", s_av_bit_depth_hint),
    ("_AVSampleRateConverterAudioQualityKey", s_av_src_quality),
    ("_NSUserDefaultsDidChangeNotification", s_defaults_did_change),
    ("_kCAAnimationPaced", s_ca_animation_paced),
    ("_kABPersonPhoneIPhoneLabel", s_ab_phone_iphone),
    ("_kABPersonPhoneMainLabel", s_ab_phone_main),
    ("_kABPersonPhoneMobileLabel", s_ab_phone_mobile),
    ("_kCTParagraphStyleAttributeName", s_ct_paragraph_attr),
    ("_kCTUnderlineStyleAttributeName", s_ct_underline_attr),
    ("_NSMallocException", s_malloc_exception),
    ("_AVCaptureSessionPreset1280x720", s_capture_720),
    ("_AVCaptureSessionPreset640x480", s_capture_480),
    ("_AVCaptureSessionPresetLow", s_capture_low),
    ("_AVCaptureSessionPresetMedium", s_capture_medium),
    ("_kCVPixelBufferPixelFormatTypeKey", s_cv_pixel_format),
    ("_MPMediaPlaylistPropertyName", s_playlist_name),
    ("_MPMediaPlaylistPropertyPersistentID", s_playlist_id),
    ("_UIImagePickerControllerOriginalImage", s_picker_original),
    ("_UIImagePickerControllerMediaType", s_picker_media_type),
    ("_UIImagePickerControllerMediaURL", s_picker_media_url),
    ("_UIImagePickerControllerEditedImage", s_picker_edited),
    ("_OBJC_IVAR_$_NSObject.isa", d_nsobject_isa_offset),
    ("_kCAMediaTimingFunctionEaseInEaseOut", s_timing_ease_in_out),
    ("_kCAMediaTimingFunctionEaseIn", s_timing_ease_in),
    ("_kCAMediaTimingFunctionEaseOut", s_timing_ease_out),
    ("_kCAMediaTimingFunctionLinear", s_timing_linear),
    ("_kUTTypeTagSpecificationKey", s_ut_tag_spec),
    ("_kUTTypeImage", s_ut_image),
    ("_kUTTypeMovie", s_ut_movie),
    ("_kUTTypeBMP", s_ut_bmp),
    ("_kUTTypeJPEG", s_ut_jpeg),
    ("_kUTTypePNG", s_ut_png),
];

fn fs_size(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileSystemSize")
}

fn fs_free(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileSystemFreeSize")
}

fn foundation_version(m: &mut Machine) -> GuestPtr {
    let p = m.alloc_static(8);
    let v = crate::uikit::device::os_release(m).foundation_number;
    m.mem_mut().write_f64(p, v);
    p
}

fn stub_binder(m: &mut Machine) {
    m.crash("dyld_stub_binder was called: lazy symbol pointers are bound at load time, so a lazy stub reached an unbound slot");
}

fn objc_empty(m: &mut Machine) -> GuestPtr {
    zero_block(m, 16)
}

fn edge_insets_zero(m: &mut Machine) -> GuestPtr {
    zero_block(m, 16)
}

fn offset_zero(m: &mut Machine) -> GuestPtr {
    zero_block(m, 8)
}

fn window_level_normal(m: &mut Machine) -> GuestPtr {
    zero_block(m, 4)
}

fn trait_direct_interaction(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(1u64 << 13).to_le_bytes());
    p
}

fn s_av_interruption(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVAudioSessionInterruptionNotification")
}

fn s_av_format_id(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVFormatIDKey")
}

fn s_av_sample_rate(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVSampleRateKey")
}

fn s_av_channels(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVNumberOfChannelsKey")
}

fn s_av_pcm_bits(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVLinearPCMBitDepthKey")
}

fn s_av_pcm_big(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVLinearPCMIsBigEndianKey")
}

fn s_av_pcm_float(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVLinearPCMIsFloatKey")
}

fn s_av_pcm_non_interleaved(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVLinearPCMIsNonInterleaved")
}

fn s_av_quality(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVEncoderAudioQualityKey")
}

fn s_av_bit_rate(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVEncoderBitRateKey")
}

fn s_av_bit_rate_per_channel(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVEncoderBitRatePerChannelKey")
}

fn s_av_bit_depth_hint(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVEncoderBitDepthHintKey")
}

fn s_av_src_quality(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVSampleRateConverterAudioQualityKey")
}

fn s_av_interruption_option(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVAudioSessionInterruptionOptionKey")
}

fn s_av_interruption_type(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVAudioSessionInterruptionTypeKey")
}

fn s_av_port_speaker(m: &mut Machine) -> GuestPtr {
    string_cell(m, "Speaker")
}

fn s_av_port_headphones(m: &mut Machine) -> GuestPtr {
    string_cell(m, "Headphones")
}

fn s_av_gravity_aspect(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVLayerVideoGravityResizeAspect")
}

fn s_av_did_play_to_end(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVPlayerItemDidPlayToEndTimeNotification")
}

fn s_file_creation_date(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileCreationDate")
}

fn s_file_posix(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFilePosixPermissions")
}

fn s_font_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFont")
}

fn s_underline_style_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSUnderline")
}

fn s_stroke_width_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSStrokeWidth")
}

fn s_app_screenshot(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationUserDidTakeScreenshotNotification")
}

fn url_session_size_unknown(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(-1i64).to_le_bytes());
    p
}

fn empty_array_singleton(m: &mut Machine) -> GuestPtr {
    let a = crate::foundation::array::new_array(m, &[]);
    crate::objc::retain(m, a)
}

fn s_wk_cookies(m: &mut Machine) -> GuestPtr {
    string_cell(m, "WKWebsiteDataTypeCookies")
}

fn s_wk_disk_cache(m: &mut Machine) -> GuestPtr {
    string_cell(m, "WKWebsiteDataTypeDiskCache")
}

fn s_wk_memory_cache(m: &mut Machine) -> GuestPtr {
    string_cell(m, "WKWebsiteDataTypeMemoryCache")
}

fn s_wk_local_storage(m: &mut Machine) -> GuestPtr {
    string_cell(m, "WKWebsiteDataTypeLocalStorage")
}

fn s_wk_session_storage(m: &mut Machine) -> GuestPtr {
    string_cell(m, "WKWebsiteDataTypeSessionStorage")
}

fn s_cm_extension_depth(m: &mut Machine) -> GuestPtr {
    string_cell(m, "Depth")
}

fn c_mpmediaitempropertyalbumtrackcount(m: &mut Machine) -> GuestPtr {
    string_cell(m, "albumTrackCount")
}

fn c_mpmediaitempropertyalbumtracknumber(m: &mut Machine) -> GuestPtr {
    string_cell(m, "albumTrackNumber")
}

fn c_mpmediaitempropertydisccount(m: &mut Machine) -> GuestPtr {
    string_cell(m, "discCount")
}

fn c_mpmediaitempropertydiscnumber(m: &mut Machine) -> GuestPtr {
    string_cell(m, "discNumber")
}

fn c_mpmediaitempropertyiscompilation(m: &mut Machine) -> GuestPtr {
    string_cell(m, "isCompilation")
}

fn c_mpmediaitempropertylyrics(m: &mut Machine) -> GuestPtr {
    string_cell(m, "lyrics")
}

fn c_nsstrikethroughstyleattributename(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSStrikethrough")
}

fn c_nsxmlparsererrordomain(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSXMLParserErrorDomain")
}

fn c_uiactivitytypeairdrop(m: &mut Machine) -> GuestPtr {
    string_cell(m, "com.apple.UIKit.activity.AirDrop")
}

fn c_nsurlisubiquitousitemkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsUbiquitousItemKey")
}

fn c_nsmetadataubiquitousitemisdownloadedkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMetadataUbiquitousItemIsDownloadedKey")
}

fn c_avplayeritemnewerrorlogentrynotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVPlayerItemNewErrorLogEntryNotification")
}

fn c_uicontentsizecategoryextrasmall(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryXS")
}

fn c_uicontentsizecategorylarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryL")
}

fn c_uicontentsizecategoryextralarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryXL")
}

fn c_uicontentsizecategoryextraextralarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryXXL")
}

fn c_uicontentsizecategoryextraextraextralarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryXXXL")
}

fn c_uicontentsizecategoryaccessibilitymedium(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryAccessibilityM")
}

fn c_uicontentsizecategoryaccessibilitylarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryAccessibilityL")
}

fn c_uicontentsizecategoryaccessibilityextralarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryAccessibilityXL")
}

fn c_uicontentsizecategoryaccessibilityextraextralarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryAccessibilityXXL")
}

fn c_uicontentsizecategoryaccessibilityextraextraextralarge(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryAccessibilityXXXL")
}

fn c_uicontentsizecategorydidchangenotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIContentSizeCategoryDidChangeNotification")
}

fn c_nsmetadataubiquitousitemdownloadingstatuscurrent(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMetadataUbiquitousItemDownloadingStatusCurrent")
}

fn c_nsmetadataubiquitousitemdownloadingstatuskey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMetadataUbiquitousItemDownloadingStatusKey")
}

fn c_nsmetadataubiquitousitemisdownloadingkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMetadataUbiquitousItemIsDownloadingKey")
}

fn c_nsmetadataubiquitousitemisuploadedkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMetadataUbiquitousItemIsUploadedKey")
}

fn c_nsmetadataubiquitousitemisuploadingkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMetadataUbiquitousItemIsUploadingKey")
}

fn c_nssystemclockdidchangenotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSSystemClockDidChangeNotification")
}

fn c_uicollectionelementkindsectionheader(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICollectionElementKindSectionHeader")
}

fn c_kcalinecapround(m: &mut Machine) -> GuestPtr {
    string_cell(m, "round")
}

fn c_kcalinejoinmiter(m: &mut Machine) -> GuestPtr {
    string_cell(m, "miter")
}

fn c_kcalinejoinbevel(m: &mut Machine) -> GuestPtr {
    string_cell(m, "bevel")
}

fn c_kuttypeutf8plaintext(m: &mut Machine) -> GuestPtr {
    string_cell(m, "public.utf8-plain-text")
}

fn c_kuttypevideo(m: &mut Machine) -> GuestPtr {
    string_cell(m, "public.video")
}

fn c_uicontentsizecategorymedium(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryM")
}

fn c_uicontentsizecategorysmall(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UICTContentSizeCategoryS")
}

fn c_uipasteboardchangednotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIPasteboardChangedNotification")
}

fn c_uipasteboardchangedtypesaddedkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIPasteboardChangedTypesAddedKey")
}

fn c_avmediatypetext(m: &mut Machine) -> GuestPtr {
    string_cell(m, "text")
}

fn c_avmediatypesubtitle(m: &mut Machine) -> GuestPtr {
    string_cell(m, "sbtl")
}

fn c_nsthreadwillexitnotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSThreadWillExitNotification")
}

fn c_kcfnumberformattercurrencycode(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterCurrencyCodeKey")
}

fn c_kcfnumberformattercurrencydecimalseparator(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterCurrencyDecimalSeparatorKey")
}

fn c_kcfdateformatterstandalonemonthsymbols(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFDateFormatterStandaloneMonthSymbolsKey")
}

fn c_kcfdateformatterveryshortstandaloneweekdaysymbols(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFDateFormatterVeryShortStandaloneWeekdaySymbolsKey")
}

fn c_nsurlpathkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "_NSURLPathKey")
}

fn c_nsurlsessiondownloadtaskresumedata(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLSessionDownloadTaskResumeData")
}

fn c_kcafillmodebackwards(m: &mut Machine) -> GuestPtr {
    string_cell(m, "backwards")
}

fn c_avfoundationerrordomain(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVFoundationErrorDomain")
}

fn c_nslocalevariantcode(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFLocaleVariantCodeKey")
}

fn c_uiapplicationopensettingsurlstring(m: &mut Machine) -> GuestPtr {
    string_cell(m, "app-settings:")
}

fn c_nskeyvaluechangeindexeskey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "indexes")
}

fn c_nsmanagedobjectcontextobjectsdidchangenotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSObjectsChangedInManagingContextNotification")
}

fn c_nsmanagedobjectcontextwillsavenotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSManagingContextWillSaveChangesNotification")
}

fn c_uiimagepickercontrollerreferenceurl(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIImagePickerControllerReferenceURL")
}

fn c_mpmediaitempropertyplaycount(m: &mut Machine) -> GuestPtr {
    string_cell(m, "playCount")
}

fn c_mpmediaitempropertylastplayeddate(m: &mut Machine) -> GuestPtr {
    string_cell(m, "lastPlayedDate")
}

fn c_uiapplicationlaunchoptionsnewsstanddownloadskey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationLaunchOptionsNewsstandDownloadsKey")
}

fn c_nsdocumenttypedocumentattribute(m: &mut Machine) -> GuestPtr {
    string_cell(m, "DocumentType")
}

fn c_nshtmltextdocumenttype(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSHTML")
}

fn c_nsplaintextdocumenttype(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSPlainText")
}

fn c_nsrtftextdocumenttype(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSRTF")
}

fn c_nsrtfdtextdocumenttype(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSRTFD")
}

fn c_nscharacterencodingdocumentattribute(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CharacterEncoding")
}

fn c_nsdefaultattributesdocumentattribute(m: &mut Machine) -> GuestPtr {
    string_cell(m, "DefaultAttributes")
}

fn c_nsbackgroundcolorattributename(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSBackgroundColor")
}

fn c_uiapplicationbackgroundrefreshstatusdidchangenotification(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationBackgroundRefreshStatusDidChangeNotification")
}

fn c_kcvimagebufferycbcrmatrixkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CVImageBufferYCbCrMatrix")
}

fn c_kcvimagebufferycbcrmatrix_itu_r_601_4(m: &mut Machine) -> GuestPtr {
    string_cell(m, "ITU_R_601_4")
}

fn c_kcmsampleattachmentkey_displayimmediately(m: &mut Machine) -> GuestPtr {
    string_cell(m, "DisplayImmediately")
}

fn c_kcmsampleattachmentkey_donotdisplay(m: &mut Machine) -> GuestPtr {
    string_cell(m, "DoNotDisplay")
}

fn c_kcmsampleattachmentkey_isdependedonbyothers(m: &mut Machine) -> GuestPtr {
    string_cell(m, "IsDependedOnByOthers")
}

fn c_uiactivitytypeaddtoreadinglist(m: &mut Machine) -> GuestPtr {
    string_cell(m, "com.apple.UIKit.activity.AddToReadingList")
}

fn c_uiactivitytypeposttoflickr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "com.apple.UIKit.activity.PostToFlickr")
}

fn c_uiactivitytypeposttovimeo(m: &mut Machine) -> GuestPtr {
    string_cell(m, "com.apple.UIKit.activity.PostToVimeo")
}

fn c_uiactivitytypeposttotencentweibo(m: &mut Machine) -> GuestPtr {
    string_cell(m, "com.apple.UIKit.activity.TencentWeibo")
}

fn c_uiaccessibilitytraitnone(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(0u64).to_le_bytes());
    p
}

fn c_uiaccessibilitytraitimage(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(4u64).to_le_bytes());
    p
}

fn c_uiaccessibilitytraitselected(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(8u64).to_le_bytes());
    p
}

fn c_uiaccessibilitytraitstatictext(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(64u64).to_le_bytes());
    p
}

fn c_uiaccessibilitytraitstartsmediasession(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(2048u64).to_le_bytes());
    p
}

fn c_uiaccessibilityscreenchangednotification(m: &mut Machine) -> GuestPtr {
    int_cell(m, 1000)
}

fn c_uiaccessibilitylayoutchangednotification(m: &mut Machine) -> GuestPtr {
    int_cell(m, 1001)
}

fn c_uiaccessibilityannouncementnotification(m: &mut Machine) -> GuestPtr {
    int_cell(m, 1008)
}

fn c_kabpersoninstantmessageserviceaim(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AIM")
}

fn c_kabpersoninstantmessageserviceicq(m: &mut Machine) -> GuestPtr {
    string_cell(m, "ICQ")
}

fn c_kabpersoninstantmessageservicejabber(m: &mut Machine) -> GuestPtr {
    string_cell(m, "Jabber")
}

fn c_kabpersoninstantmessageservicemsn(m: &mut Machine) -> GuestPtr {
    string_cell(m, "MSN")
}

fn c_kabpersoninstantmessageserviceyahoo(m: &mut Machine) -> GuestPtr {
    string_cell(m, "Yahoo")
}

fn c_nsurlubiquitousitemdownloadingstatuskey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLUbiquitousItemDownloadingStatusKey")
}

fn c_nsurlubiquitousitemdownloadingstatusnotdownloaded(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLUbiquitousItemDownloadingStatusNotDownloaded")
}

fn c_kcgimagepropertypixelwidth(m: &mut Machine) -> GuestPtr {
    string_cell(m, "PixelWidth")
}

fn c_kcgimagepropertypixelheight(m: &mut Machine) -> GuestPtr {
    string_cell(m, "PixelHeight")
}

fn c_kcgimagepropertygifdictionary(m: &mut Machine) -> GuestPtr {
    string_cell(m, "{GIF}")
}

fn c_kcgimagepropertygifdelaytime(m: &mut Machine) -> GuestPtr {
    string_cell(m, "DelayTime")
}

fn c_kcgimagepropertygifunclampeddelaytime(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UnclampedDelayTime")
}

fn c_kcgimagesourcethumbnailmaxpixelsize(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCGImageSourceThumbnailMaxPixelSize")
}

fn c_kcgimagesourcecreatethumbnailfromimagealways(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCGImageSourceCreateThumbnailFromImageAlways")
}

fn c_kcgimagesourcecreatethumbnailwithtransform(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCGImageSourceCreateThumbnailWithTransform")
}

fn c_kcfstreampropertyappendtofile(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamPropertyAppendToFile")
}

fn c_kcfstreampropertysslpeertrust(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFStreamPropertySSLPeerTrust")
}

fn c_kcfnumberformattercurrencygroupingseparator(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterCurrencyGroupingSeparatorKey")
}

fn c_kcfnumberformattercurrencysymbol(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterCurrencySymbolKey")
}

fn c_kcfnumberformatterdecimalseparator(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterDecimalSeparatorKey")
}

fn c_kcfnumberformattergroupingseparator(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterGroupingSeparatorKey")
}

fn c_kcfnumberformattergroupingsize(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterGroupingSizeKey")
}

fn c_kcfnumberformatterusegroupingseparator(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterUseGroupingSeparatorKey")
}

fn c_kcfnumberformatterzerosymbol(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterZeroSymbolKey")
}

fn c_kcfnumberformatterinternationalcurrencysymbol(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterInternationalCurrencySymbolKey")
}

fn c_kcfnumberformattermaxfractiondigits(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterMaxFractionDigitsKey")
}

fn c_kcfnumberformatterminfractiondigits(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterMinFractionDigitsKey")
}

fn c_kcfnumberformatterminintegerdigits(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterMinIntegerDigitsKey")
}

fn c_kcfnumberformatterminussign(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterMinusSignKey")
}

fn c_kcfnumberformatternegativeprefix(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterNegativePrefixKey")
}

fn c_kcfnumberformatternegativesuffix(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterNegativeSuffixKey")
}

fn c_kcfnumberformatterpositiveprefix(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterPositivePrefixKey")
}

fn c_kcfnumberformatterpositivesuffix(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterPositiveSuffixKey")
}

fn c_kcfnumberformatterroundingincrement(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterRoundingIncrementKey")
}

fn c_kcfnumberformattersecondarygroupingsize(m: &mut Machine) -> GuestPtr {
    string_cell(m, "kCFNumberFormatterSecondaryGroupingSizeKey")
}

fn c_phimageresultrequestidkey(m: &mut Machine) -> GuestPtr {
    string_cell(m, "PHImageResultRequestIDKey")
}

fn c_phimagemanagermaximumsize(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_f32(p, -1.0);
    m.mem_mut().write_f32(p + 4, -1.0);
    p
}

fn s_fg_color_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSColor")
}

fn s_paragraph_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSParagraphStyle")
}

fn s_locale_identifier(m: &mut Machine) -> GuestPtr {
    string_cell(m, "locale:identifier")
}

fn s_url_failing_string(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSErrorFailingURLStringKey")
}

fn s_url_failing_url(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSErrorFailingURLKey")
}

fn s_url_error_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURL")
}

fn s_url_is_directory(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsDirectoryKey")
}

fn s_url_excluded_backup(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsExcludedFromBackupKey")
}

fn s_url_name(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLNameKey")
}

fn s_url_parent(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLParentDirectoryURLKey")
}

fn s_url_is_regular(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsRegularFileKey")
}

fn s_url_file_size(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLFileSizeKey")
}

fn s_url_total_file_size(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLTotalFileSizeKey")
}

fn s_url_allocated_size(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLFileAllocatedSizeKey")
}

fn s_url_total_allocated_size(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLTotalFileAllocatedSizeKey")
}

fn s_url_creation_date(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLCreationDateKey")
}

fn s_url_modification_date(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLContentModificationDateKey")
}

fn s_url_access_date(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLContentAccessDateKey")
}

fn s_url_attribute_date(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLAttributeModificationDateKey")
}

fn s_url_is_symlink(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsSymbolicLinkKey")
}

fn s_url_is_hidden(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsHiddenKey")
}

fn s_url_is_readable(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsReadableKey")
}

fn s_url_is_writable(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLIsWritableKey")
}

fn s_url_resource_type(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLFileResourceTypeKey")
}

fn s_url_type_directory(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLFileResourceTypeDirectory")
}

fn s_url_type_regular(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLFileResourceTypeRegular")
}

fn s_sk_item_id(m: &mut Machine) -> GuestPtr {
    string_cell(m, "id")
}

fn s_app_status_frame_changed(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationDidChangeStatusBarFrameNotification")
}

fn s_app_status_orientation_changed(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationDidChangeStatusBarOrientationNotification")
}

fn s_app_memory_warning(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationDidReceiveMemoryWarningNotification")
}

fn s_launch_source_app(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationLaunchOptionsSourceApplicationKey")
}

fn s_launch_url(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationLaunchOptionsURLKey")
}

fn s_launch_user_activity_dictionary(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationLaunchOptionsUserActivityDictionaryKey")
}

fn s_launch_user_activity(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationLaunchOptionsUserActivityKey")
}

fn s_user_activity_browsing_web(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSUserActivityTypeBrowsingWeb")
}

fn s_protected_available(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationProtectedDataDidBecomeAvailable")
}

fn s_protected_unavailable(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationProtectedDataWillBecomeUnavailable")
}

fn s_significant_time(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationSignificantTimeChangeNotification")
}

fn s_status_frame_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationStatusBarFrameUserInfoKey")
}

fn s_status_frame_will(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationWillChangeStatusBarFrameNotification")
}

fn s_status_orientation_will(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIApplicationWillChangeStatusBarOrientationNotification")
}

fn s_battery_level(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIDeviceBatteryLevelDidChangeNotification")
}

fn s_battery_state(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIDeviceBatteryStateDidChangeNotification")
}

fn s_proximity(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIDeviceProximityStateDidChangeNotification")
}

fn s_kb_did_change_frame(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIKeyboardDidChangeFrameNotification")
}

fn s_kb_will_change_frame(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIKeyboardWillChangeFrameNotification")
}

fn s_table_selection(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UITableViewSelectionDidChangeNotification")
}

fn s_window_key(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIWindowDidBecomeKeyNotification")
}

fn s_window_visible(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIWindowDidBecomeVisibleNotification")
}

fn s_window_resign(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIWindowDidResignKeyNotification")
}

fn s_fill_both(m: &mut Machine) -> GuestPtr {
    string_cell(m, "both")
}

fn s_fill_forwards(m: &mut Machine) -> GuestPtr {
    string_cell(m, "forwards")
}

fn s_timing_ease_in_out(m: &mut Machine) -> GuestPtr {
    string_cell(m, "easeInEaseOut")
}

fn s_timing_ease_in(m: &mut Machine) -> GuestPtr {
    string_cell(m, "easeIn")
}

fn s_timing_ease_out(m: &mut Machine) -> GuestPtr {
    string_cell(m, "easeOut")
}

fn s_timing_linear(m: &mut Machine) -> GuestPtr {
    string_cell(m, "linear")
}

fn s_ut_tag_spec(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UTTypeTagSpecification")
}

fn s_ut_image(m: &mut Machine) -> GuestPtr {
    string_cell(m, "public.image")
}

fn s_ut_movie(m: &mut Machine) -> GuestPtr {
    string_cell(m, "public.movie")
}

fn s_ut_bmp(m: &mut Machine) -> GuestPtr {
    string_cell(m, "com.microsoft.bmp")
}

fn s_ut_jpeg(m: &mut Machine) -> GuestPtr {
    string_cell(m, "public.jpeg")
}

fn s_ut_png(m: &mut Machine) -> GuestPtr {
    string_cell(m, "public.png")
}

fn s_fill_removed(m: &mut Machine) -> GuestPtr {
    string_cell(m, "removed")
}

fn s_gravity_resize(m: &mut Machine) -> GuestPtr {
    string_cell(m, "resize")
}

fn s_filter_linear(m: &mut Machine) -> GuestPtr {
    string_cell(m, "linear")
}

fn s_filter_nearest(m: &mut Machine) -> GuestPtr {
    string_cell(m, "nearest")
}

fn s_filter_trilinear(m: &mut Machine) -> GuestPtr {
    string_cell(m, "trilinear")
}

fn s_gravity_resize_aspect(m: &mut Machine) -> GuestPtr {
    string_cell(m, "resizeAspect")
}

fn s_gravity_resize_aspect_fill(m: &mut Machine) -> GuestPtr {
    string_cell(m, "resizeAspectFill")
}

fn s_gravity_center(m: &mut Machine) -> GuestPtr {
    string_cell(m, "center")
}

fn s_gravity_top(m: &mut Machine) -> GuestPtr {
    string_cell(m, "top")
}

fn s_gravity_bottom(m: &mut Machine) -> GuestPtr {
    string_cell(m, "bottom")
}

fn s_gravity_left(m: &mut Machine) -> GuestPtr {
    string_cell(m, "left")
}

fn s_gravity_right(m: &mut Machine) -> GuestPtr {
    string_cell(m, "right")
}

fn s_gravity_top_left(m: &mut Machine) -> GuestPtr {
    string_cell(m, "topLeft")
}

fn s_gravity_top_right(m: &mut Machine) -> GuestPtr {
    string_cell(m, "topRight")
}

fn s_gravity_bottom_left(m: &mut Machine) -> GuestPtr {
    string_cell(m, "bottomLeft")
}

fn s_gravity_bottom_right(m: &mut Machine) -> GuestPtr {
    string_cell(m, "bottomRight")
}

fn s_route_change(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVAudioSessionRouteChangeNotification")
}

fn s_route_change_reason(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVAudioSessionRouteChangeReasonKey")
}

fn s_silence_secondary(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVAudioSessionSilenceSecondaryAudioHintNotification")
}

fn s_movie_source_type(m: &mut Machine) -> GuestPtr {
    string_cell(m, "MPMovieSourceTypeAvailableNotification")
}

fn s_av_media_audio(m: &mut Machine) -> GuestPtr {
    string_cell(m, "soun")
}

fn s_av_media_video(m: &mut Machine) -> GuestPtr {
    string_cell(m, "vide")
}

fn s_ct_font_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFont")
}

fn s_ct_fg_color_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CTForegroundColor")
}

fn s_ct_ligature_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSLigature")
}

fn s_ct_stroke_color_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "CTStrokeColor")
}

fn s_ct_stroke_width_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSStrokeWidth")
}

fn s_undefined_key_exception(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSUnknownKeyException")
}

fn s_defaults_did_change(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSUserDefaultsDidChangeNotification")
}

fn s_ca_animation_paced(m: &mut Machine) -> GuestPtr {
    string_cell(m, "paced")
}

fn s_ab_phone_iphone(m: &mut Machine) -> GuestPtr {
    string_cell(m, "iPhone")
}

fn s_ab_phone_main(m: &mut Machine) -> GuestPtr {
    string_cell(m, "_$!<Main>!$_")
}

fn s_ab_phone_mobile(m: &mut Machine) -> GuestPtr {
    string_cell(m, "_$!<Mobile>!$_")
}

fn s_ct_paragraph_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSParagraphStyle")
}

fn s_ct_underline_attr(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSUnderline")
}

fn s_malloc_exception(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSMallocException")
}

fn s_capture_720(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVCaptureSessionPreset1280x720")
}

fn s_capture_480(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVCaptureSessionPreset640x480")
}

fn s_capture_low(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVCaptureSessionPresetLow")
}

fn s_capture_medium(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVCaptureSessionPresetMedium")
}

fn s_cv_pixel_format(m: &mut Machine) -> GuestPtr {
    string_cell(m, "PixelFormatType")
}

fn s_playlist_name(m: &mut Machine) -> GuestPtr {
    string_cell(m, "name")
}

fn s_playlist_id(m: &mut Machine) -> GuestPtr {
    string_cell(m, "playlistPersistentID")
}

fn s_picker_media_type(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIImagePickerControllerMediaType")
}

fn s_picker_media_url(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIImagePickerControllerMediaURL")
}

fn s_picker_original(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIImagePickerControllerOriginalImage")
}

fn s_picker_edited(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UIImagePickerControllerEditedImage")
}

fn d_nsobject_isa_offset(m: &mut Machine) -> GuestPtr {
    int_cell(m, 0)
}

pub const FUNCTIONS: &[(&str, HostFn)] = &[
    ("dyld_stub_binder", stub_binder),
];

fn s_ui_tracking_mode(m: &mut Machine) -> GuestPtr {
    string_cell(m, "UITrackingRunLoopMode")
}

fn s_av_playback_stalled(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVPlayerItemPlaybackStalledNotification")
}

fn s_sk_campaign_token(m: &mut Machine) -> GuestPtr {
    string_cell(m, "ct")
}

fn s_sk_provider_token(m: &mut Machine) -> GuestPtr {
    string_cell(m, "pt")
}

fn s_av_failed_to_end_error(m: &mut Machine) -> GuestPtr {
    string_cell(m, "AVPlayerItemFailedToPlayToEndTimeErrorKey")
}

fn trait_not_enabled(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(1u64 << 8).to_le_bytes());
    p
}

fn trait_updates_frequently(m: &mut Machine) -> GuestPtr {
    let p = zero_block(m, 8);
    m.mem_mut().write_bytes(p, &(1u64 << 9).to_le_bytes());
    p
}

fn s_sk_affiliate_token(m: &mut Machine) -> GuestPtr {
    string_cell(m, "at")
}

fn s_url_localized_name(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSURLLocalizedNameKey")
}

fn s_fh_data_available(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileHandleDataAvailableNotification")
}

fn s_fh_read_completion(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileHandleReadCompletionNotification")
}

fn s_fh_read_to_end(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileHandleReadToEndOfFileCompletionNotification")
}

fn s_fh_connection_accepted(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileHandleConnectionAcceptedNotification")
}

fn s_fh_data_item(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileHandleNotificationDataItem")
}

fn s_fh_file_handle_item(m: &mut Machine) -> GuestPtr {
    string_cell(m, "NSFileHandleNotificationFileHandleItem")
}

#[cfg(test)]
mod tests {
    use crate::testbench::Bench;

    fn data_ptr(b: &mut Bench, sym: &str) -> u32 {
        crate::dyld::resolve_symbol(&mut b.m, sym).unwrap_or_else(|e| panic!("{sym}: {e}"))
    }

    fn data_string(b: &mut Bench, sym: &str) -> String {
        let p = data_ptr(b, sym);
        let id = b.read_u32(p);
        b.string_of(id).unwrap_or_default()
    }

    #[test]
    fn image_media_layer_and_accessibility_constants_hold_apple_values() {
        let mut b = Bench::new();
        assert_eq!(data_string(&mut b, "_kCGImagePropertyGIFDictionary"), "{GIF}");
        assert_eq!(data_string(&mut b, "_kCGImagePropertyGIFDelayTime"), "DelayTime");
        assert_eq!(data_string(&mut b, "_kCGImagePropertyGIFUnclampedDelayTime"), "UnclampedDelayTime");
        assert_eq!(data_string(&mut b, "_kCMSampleAttachmentKey_IsDependedOnByOthers"), "IsDependedOnByOthers");
        assert_eq!(data_string(&mut b, "_kCALineJoinBevel"), "bevel");
        let p = data_ptr(&mut b, "_UIAccessibilityAnnouncementNotification");
        assert_eq!(b.read_u32(p), 1008);
        let p = data_ptr(&mut b, "_UIOffsetZero");
        assert_eq!(b.read(p, 8), vec![0; 8]);
    }
}
