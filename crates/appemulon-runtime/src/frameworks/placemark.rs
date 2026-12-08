use crate::foundation::dictionary;
use crate::objc::{self, free_object, msg, ClassTemplate, Id, Sel, NIL};
use crate::Machine;

#[derive(Clone, Copy)]
enum Field {
    Name,
    Thoroughfare,
    SubThoroughfare,
    Locality,
    SubLocality,
    AdministrativeArea,
    SubAdministrativeArea,
    PostalCode,
    IsoCountryCode,
    Country,
    InlandWater,
    Ocean,
}

const FIELDS: usize = 12;

const ADDRESS_KEYS: &[(Field, &str)] = &[
    (Field::Name, "Name"),
    (Field::Thoroughfare, "Thoroughfare"),
    (Field::SubThoroughfare, "SubThoroughfare"),
    (Field::Locality, "City"),
    (Field::SubLocality, "SubLocality"),
    (Field::AdministrativeArea, "State"),
    (Field::SubAdministrativeArea, "SubAdministrativeArea"),
    (Field::PostalCode, "ZIP"),
    (Field::IsoCountryCode, "CountryCode"),
    (Field::Country, "Country"),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct PlacemarkData {
    fields: Vec<Id>,
    address: Id,
    location: Id,
    region: Id,
    areas: Id,
}

impl PlacemarkData {
    fn owned(&self) -> Vec<Id> {
        let mut v = self.fields.clone();
        v.extend([self.address, self.location, self.region, self.areas]);
        v
    }
}

fn copy_of(m: &mut Machine, o: Id) -> Id {
    if o == NIL {
        NIL
    } else {
        msg(m, o, "copy", &[])
    }
}

fn store(m: &mut Machine, this: Id, d: PlacemarkData) {
    if let Some(old) = m.objc.host::<PlacemarkData>(this).map(|p| p.owned()) {
        for o in old {
            objc::release(m, o);
        }
    }
    m.objc.set_host(this, d);
}

fn init_with_placemark(m: &mut Machine) {
    let (this, _sel, other): (Id, Sel, Id) = m.args();
    let src = m.objc.host::<PlacemarkData>(other).map(|p| (p.fields.clone(), p.address, p.location, p.region, p.areas));
    let Some((fields, address, location, region, areas)) = src else {
        store(m, this, PlacemarkData { fields: vec![NIL; FIELDS], ..PlacemarkData::default() });
        m.ret_u32(this);
        return;
    };
    let fields: Vec<Id> = fields.into_iter().map(|f| copy_of(m, f)).collect();
    let d = PlacemarkData { fields, address: copy_of(m, address), location: objc::retain(m, location), region: objc::retain(m, region), areas: copy_of(m, areas) };
    store(m, this, d);
    m.ret_u32(this);
}

fn mk_init(m: &mut Machine) {
    let (this, _sel, lat, lon, address): (Id, Sel, f64, f64, Id) = m.args();
    let mut fields = vec![NIL; FIELDS];
    if address != NIL {
        for (f, key) in ADDRESS_KEYS {
            let v = dictionary::get_str(m, address, key);
            if v != NIL && objc::is_kind_of(m, v, "NSString") {
                fields[*f as usize] = copy_of(m, v);
            }
        }
    }
    let loc = objc::msg_class(m, "CLLocation", "alloc", &[]);
    let (a, b) = (lat.to_bits(), lon.to_bits());
    let location = msg(m, loc, "initWithLatitude:longitude:", &[a as u32, (a >> 32) as u32, b as u32, (b >> 32) as u32]);
    let address = copy_of(m, address);
    store(m, this, PlacemarkData { fields, address, location, region: NIL, areas: NIL });
    m.ret_u32(this);
}

fn field(m: &mut Machine, f: Field) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PlacemarkData>(this).and_then(|p| p.fields.get(f as usize).copied()).unwrap_or(NIL);
    m.ret_u32(r);
}

macro_rules! getter {
    ($name:ident, $f:expr) => {
        fn $name(m: &mut Machine) {
            field(m, $f)
        }
    };
}

getter!(name, Field::Name);
getter!(thoroughfare, Field::Thoroughfare);
getter!(sub_thoroughfare, Field::SubThoroughfare);
getter!(locality, Field::Locality);
getter!(sub_locality, Field::SubLocality);
getter!(administrative_area, Field::AdministrativeArea);
getter!(sub_administrative_area, Field::SubAdministrativeArea);
getter!(postal_code, Field::PostalCode);
getter!(iso_country_code, Field::IsoCountryCode);
getter!(country, Field::Country);
getter!(inland_water, Field::InlandWater);
getter!(ocean, Field::Ocean);

fn object(m: &mut Machine, f: fn(&PlacemarkData) -> Id) {
    let (this, _sel): (Id, Sel) = m.args();
    let r = m.objc.host::<PlacemarkData>(this).map(f).unwrap_or(NIL);
    m.ret_u32(r);
}

fn address_dictionary(m: &mut Machine) {
    object(m, |p| p.address)
}

fn location(m: &mut Machine) {
    object(m, |p| p.location)
}

fn region(m: &mut Machine) {
    object(m, |p| p.region)
}

fn areas_of_interest(m: &mut Machine) {
    object(m, |p| p.areas)
}

fn coordinate(m: &mut Machine) {
    let (dest, (this, _sel)): (appemulon_cpu::GuestPtr, (Id, Sel)) = m.args_stret();
    let loc = m.objc.host::<PlacemarkData>(this).map(|p| p.location).unwrap_or(NIL);
    if loc == NIL {
        m.mem_mut().write_bytes(dest, &[0u8; 16]);
        return;
    }
    let tmp = m.heap.alloc(16);
    let sel = objc::sel(m, "coordinate");
    objc::msg_send_stret(m, tmp, loc, sel, &[]);
    let b = m.mem().bytes(tmp, 16).to_vec();
    m.heap.free(tmp);
    m.mem_mut().write_bytes(dest, &b);
}

fn copy_with_zone(m: &mut Machine) {
    let (this, _sel, _zone): (Id, Sel, u32) = m.args();
    let r = objc::retain(m, this);
    m.ret_u32(r);
}

fn dealloc(m: &mut Machine) {
    let (this, _sel): (Id, Sel) = m.args();
    if let Some(owned) = m.objc.host::<PlacemarkData>(this).map(|p| p.owned()) {
        for o in owned {
            objc::release(m, o);
        }
    }
    free_object(m, this);
}

const PLACEMARK_METHODS: &[(&str, crate::HostFn)] = &[
    ("initWithPlacemark:", init_with_placemark),
    ("name", name),
    ("thoroughfare", thoroughfare),
    ("subThoroughfare", sub_thoroughfare),
    ("locality", locality),
    ("subLocality", sub_locality),
    ("administrativeArea", administrative_area),
    ("subAdministrativeArea", sub_administrative_area),
    ("postalCode", postal_code),
    ("ISOcountryCode", iso_country_code),
    ("country", country),
    ("inlandWater", inland_water),
    ("ocean", ocean),
    ("addressDictionary", address_dictionary),
    ("location", location),
    ("region", region),
    ("areasOfInterest", areas_of_interest),
    ("copyWithZone:", copy_with_zone),
    ("dealloc", dealloc),
];

pub const CLASSES: &[ClassTemplate] = &[
    ClassTemplate { name: "CLPlacemark", superclass: Some("NSObject"), class_methods: &[], instance_methods: PLACEMARK_METHODS },
    ClassTemplate {
        name: "MKPlacemark",
        superclass: Some("CLPlacemark"),
        class_methods: &[],
        instance_methods: &[("initWithCoordinate:addressDictionary:", mk_init), ("coordinate", coordinate)],
    },
];
