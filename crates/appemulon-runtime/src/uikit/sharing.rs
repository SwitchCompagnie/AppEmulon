use crate::objc::ClassTemplate;

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "UIPrintInteractionController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIActivityItemProvider", superclass: Some("NSOperation"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIActivity", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIDocumentInteractionController", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
];
