use crate::objc::ClassTemplate;

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "UISplitViewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UIPageViewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
];
