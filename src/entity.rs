//! `App\Entity\User` and `App\Entity\Chirp` for Doctrine, on the tables of the
//! original's Eloquent models.

use std::sync::{Arc, Once};

use php2rs_compatibility_tools::value::datetime::{DateTimeImmutable, TimeZone};
use php2rs_compatibility_tools::value::{Object, Thrown, Value};
use php2rs_doctrine_orm::mapping::attributes::{
    ClassAttributes, Column, Entity, GeneratedValue, Id, JoinColumn, JoinColumnProperties,
    ManyToOne, MappingAttribute, Table, register_attributes,
};
use php2rs_doctrine_orm::mapping::driver::attribute_driver::Paths;
use php2rs_doctrine_orm::mapping::register_orm_classes;
use php2rs_doctrine_orm::object::{EntityObject, method, register_method};
use php2rs_doctrine_persistence::mapping::driver::ClassNames;
use php2rs_doctrine_persistence::php_reflection::{
    ClassInfo, PropertyInfo, Visibility, register_class,
};

/// `App\Entity\User::class`.
pub const USER: &str = "App\\Entity\\User";
/// `App\Entity\Chirp::class`.
pub const CHIRP: &str = "App\\Entity\\Chirp";

fn property(name: &str, ty: &str) -> PropertyInfo {
    PropertyInfo::typed(name, ty, true)
        .visibility(Visibility::Private)
        .default_value(Value::Null)
}

fn column(ty: &str) -> MappingAttribute {
    let r#type = Some(ty.to_owned());
    Column {
        r#type,
        ..Column::default()
    }
    .into()
}

fn nullable_column(ty: &str) -> MappingAttribute {
    let r#type = Some(ty.to_owned());
    Column {
        r#type,
        nullable: true,
        ..Column::default()
    }
    .into()
}

fn table(name: &str) -> Table {
    Table {
        name: Some(name.to_owned()),
        ..Table::default()
    }
}

fn id() -> [MappingAttribute; 3] {
    [
        Id::default().into(),
        GeneratedValue::default().into(),
        column("integer"),
    ]
}

fn declare(name: &'static str, properties: Vec<PropertyInfo>, attributes: ClassAttributes) {
    let class = properties
        .into_iter()
        .fold(ClassInfo::class(name), ClassInfo::property)
        .new_instance(Arc::new(move || new(name)));
    register_class(class);
    register_attributes(attributes);
}

/// `get<Name>()` for each property.
fn getters(class: &str, getters: &[(&str, &'static str)]) {
    for &(getter, property) in getters {
        let body = method(move |this, _| get(this, property));
        register_method(class, getter, body);
    }
}

/// The entity classes, in place of the directory that Doctrine reads in PHP.
pub fn classes() -> Paths {
    Paths::Locator(Arc::new(ClassNames::new([USER, CHIRP])))
}

/// Declares the entity classes, once for the program.
pub fn register() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        const DATE: &str = "DateTimeImmutable";
        register_orm_classes();
        declare(
            USER,
            vec![
                property("id", "int"),
                property("name", "string"),
                property("email", "string"),
                property("password", "string"),
                property("createdAt", DATE),
                property("updatedAt", DATE),
            ],
            ClassAttributes::new(USER)
                .class(Entity::default())
                .class(table("users"))
                .property("id", id())
                .property("name", [column("string")])
                .property("email", [column("string")])
                .property("password", [column("string")])
                .property("createdAt", [nullable_column("datetime_immutable")])
                .property("updatedAt", [nullable_column("datetime_immutable")]),
        );
        getters(
            USER,
            &[("getId", "id"), ("getName", "name"), ("getEmail", "email")],
        );
        declare(
            CHIRP,
            vec![
                property("id", "int"),
                property("user", USER),
                property("message", "string"),
                property("createdAt", DATE),
                property("updatedAt", DATE),
            ],
            ClassAttributes::new(CHIRP)
                .class(Entity::default())
                .class(table("chirps"))
                .property("id", id())
                .property(
                    "user",
                    [
                        ManyToOne {
                            target_entity: Some(USER.to_owned()),
                            ..ManyToOne::default()
                        }
                        .into(),
                        JoinColumn(JoinColumnProperties {
                            nullable: Some(false),
                            ..JoinColumnProperties::default()
                        })
                        .into(),
                    ],
                )
                .property("message", [column("string")])
                .property("createdAt", [nullable_column("datetime_immutable")])
                .property("updatedAt", [nullable_column("datetime_immutable")]),
        );
        getters(
            CHIRP,
            &[
                ("getId", "id"),
                ("getUser", "user"),
                ("getMessage", "message"),
                ("getCreatedAt", "createdAt"),
            ],
        );
        register_method(
            CHIRP,
            "isEdited",
            method(|this, _| {
                let time = |property| get(this, property).map(|value| timestamp(&value));
                let edited = time("createdAt")?
                    .zip(time("updatedAt")?)
                    .is_some_and(|(created, updated)| updated > created + 5);
                Ok(Value::Bool(edited))
            }),
        );
    });
}

fn timestamp(value: &Value) -> Option<i64> {
    match value {
        Value::Object(date) => date.downcast_ref().map(DateTimeImmutable::timestamp),
        _ => None,
    }
}

fn entity(object: &Object) -> Result<&EntityObject, Thrown> {
    object
        .downcast_ref::<EntityObject>()
        .ok_or_else(|| Thrown::new("TypeError", "an entity expected", 0))
}

/// `new $class()`.
///
/// # Errors
///
/// The class is not declared.
pub fn new(class: &str) -> Result<Object, Thrown> {
    EntityObject::object(class)
        .ok_or_else(|| Thrown::new("Error", format!("Class \"{class}\" not found"), 0))
}

/// `$object->$property`. It loads a lazy object first.
///
/// # Errors
///
/// What the load reports.
pub fn get(object: &Object, property: &str) -> Result<Value, Thrown> {
    Ok(entity(object)?.read(property)?.unwrap_or(Value::Null))
}

/// `$object->$property = $value`.
///
/// # Errors
///
/// What the load of a lazy object reports, or an unknown property.
pub fn set(object: &Object, property: &str, value: impl Into<Value>) -> Result<(), Thrown> {
    if entity(object)?.assign(property, value.into())? {
        return Ok(());
    }
    Err(Thrown::new("Error", format!("no property {property}"), 0))
}

/// The time now, for a date column.
pub fn now() -> Value {
    DateTimeImmutable::now(TimeZone::Offset(0)).object()
}
