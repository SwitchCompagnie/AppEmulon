use crate::frameworks::DataFn;
use crate::Machine;
use appemulon_cpu::GuestPtr;

fn query_did_start_gathering_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryDidStartGatheringNotification")
}

fn query_gathering_progress_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryGatheringProgressNotification")
}

fn query_did_finish_gathering_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryDidFinishGatheringNotification")
}

fn query_did_update_notification(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryDidUpdateNotification")
}

fn query_ubiquitous_documents_scope(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryUbiquitousDocumentsScope")
}

fn query_ubiquitous_data_scope(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "NSMetadataQueryUbiquitousDataScope")
}

fn item_f_s_name_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSName")
}

fn item_display_name_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemDisplayName")
}

fn item_u_r_l_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemURL")
}

fn item_path_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemPath")
}

fn item_f_s_size_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSSize")
}

fn item_f_s_creation_date_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSCreationDate")
}

fn item_f_s_content_change_date_key(m: &mut Machine) -> GuestPtr {
    crate::frameworks::cfbase::string_cell(m, "kMDItemFSContentChangeDate")
}

pub const DATA: &[(&str, DataFn)] = &[
    ("_NSMetadataQueryDidStartGatheringNotification", query_did_start_gathering_notification),
    ("_NSMetadataQueryGatheringProgressNotification", query_gathering_progress_notification),
    ("_NSMetadataQueryDidFinishGatheringNotification", query_did_finish_gathering_notification),
    ("_NSMetadataQueryDidUpdateNotification", query_did_update_notification),
    ("_NSMetadataQueryUbiquitousDocumentsScope", query_ubiquitous_documents_scope),
    ("_NSMetadataQueryUbiquitousDataScope", query_ubiquitous_data_scope),
    ("_NSMetadataItemFSNameKey", item_f_s_name_key),
    ("_NSMetadataItemDisplayNameKey", item_display_name_key),
    ("_NSMetadataItemURLKey", item_u_r_l_key),
    ("_NSMetadataItemPathKey", item_path_key),
    ("_NSMetadataItemFSSizeKey", item_f_s_size_key),
    ("_NSMetadataItemFSCreationDateKey", item_f_s_creation_date_key),
    ("_NSMetadataItemFSContentChangeDateKey", item_f_s_content_change_date_key),
];
