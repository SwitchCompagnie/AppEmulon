use crate::objc::ClassTemplate;

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "UICollectionView", superclass: Some("UIScrollView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionReusableView", superclass: Some("UIView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewCell", superclass: Some("UICollectionReusableView"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewLayout", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewFlowLayout", superclass: Some("UICollectionViewLayout"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewLayoutAttributes", superclass: Some("NSObject"), class_methods: &[], instance_methods: &[] },
    ClassTemplate { name: "UICollectionViewController", superclass: Some("UIViewController"), class_methods: &[], instance_methods: &[] },
];
