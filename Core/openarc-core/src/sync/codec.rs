//! The JSON of sync and of the session's stored records, as the app's `Codable` types read and write it.
//!
//! Decoding follows each Swift `init(from:)`: which keys are required, which may hold null, and which a
//! bad value fails or drops. Encoding follows each `encode(to:)` key by key, so a value written with the
//! same output format has the bytes Swift gave it (`json`).

use std::collections::HashMap;

use serde_json::Value;

use super::boosts::{CoreSyncBoostBaseline, CoreSyncBoostBaselineEntry, InvalidMutation};
use super::json::{self, Decoded, Json, Keyed, Object, array, boolean, double, error, integer, string, strings};
use super::mobile_tabs::{self, CoreSyncMobileTabBaseline, CoreSyncMobileTabBaselineEntry};
use super::model::*;
use super::outbox::{CoreSyncBaseline, CoreSyncBaselineEntity};
use super::{archive, boosts, expiry};

// MARK: - Shared values

pub fn placement(value: &Value) -> Decoded<CoreTabPlacement> {
    match value.as_str() {
        Some("temporary") => Ok(CoreTabPlacement::Temporary),
        Some("spacePinned") => Ok(CoreTabPlacement::SpacePinned),
        Some("app") => Ok(CoreTabPlacement::App),
        _ => error("unknown placement"),
    }
}

pub fn placement_raw(placement: CoreTabPlacement) -> &'static str {
    match placement {
        CoreTabPlacement::Temporary => "temporary",
        CoreTabPlacement::SpacePinned => "spacePinned",
        CoreTabPlacement::App => "app",
    }
}

fn placement_json(placement: CoreTabPlacement) -> Json {
    Json::string(placement_raw(placement))
}

fn entity_type(value: &Value) -> Decoded<CoreSyncEntityType> {
    value.as_str().and_then(CoreSyncEntityType::from_raw).map_or_else(|| error("unknown entity type"), Ok)
}

fn entity_type_json(entity_type: CoreSyncEntityType) -> Json {
    Json::string(entity_type.raw())
}

fn some_string(value: &Option<String>) -> Option<Json> {
    value.as_deref().map(Json::string)
}

fn some_double(value: Option<f64>) -> Option<Json> {
    value.map(Json::Double)
}

fn strict_raw<'a>(value: &'a Value, allowed: &[&str]) -> Decoded<&'a str> {
    match value.as_str() {
        Some(raw) if allowed.contains(&raw) => Ok(raw),
        _ => error("unknown raw value"),
    }
}

// MARK: - Version 2

pub fn space_payload(value: &Value) -> Decoded<CoreSyncSpacePayload> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncSpacePayload {
        title: keys.decode("title", string)?,
        system_image_name: keys.decode("systemImageName", string)?,
        rank: keys.decode("rank", double)?,
        is_pinned_section_collapsed: keys.decode("isPinnedSectionCollapsed", boolean)?,
        selected_tab_id: keys.decode_if_present("selectedTabID", string)?,
    })
}

pub fn space_payload_json(data: &CoreSyncSpacePayload) -> Json {
    Object::new()
        .put("title", Json::string(&data.title))
        .put("systemImageName", Json::string(&data.system_image_name))
        .put("rank", Json::Double(data.rank))
        .put("isPinnedSectionCollapsed", Json::Bool(data.is_pinned_section_collapsed))
        .put_some("selectedTabID", some_string(&data.selected_tab_id))
        .build()
}

pub fn tab_payload(value: &Value) -> Decoded<CoreSyncTabPayload> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncTabPayload {
        space_id: keys.decode("spaceID", string)?,
        placement: keys.decode("placement", placement)?,
        rank: keys.decode("rank", double)?,
        url_string: keys.decode("urlString", string)?,
        pinned_url_string: keys.decode_if_present("pinnedURLString", string)?,
        title: keys.decode_if_present("title", string)?,
        user_title_override: keys.decode_if_present("userTitleOverride", string)?,
        favicon_url_string: keys.decode_if_present("faviconURLString", string)?,
        last_activity_at: keys.decode_if_present("lastActivityAt", string)?,
        pinned_folder_id: keys.decode_if_present("pinnedFolderID", string)?,
    })
}

pub fn tab_payload_json(data: &CoreSyncTabPayload) -> Json {
    Object::new()
        .put("spaceID", Json::string(&data.space_id))
        .put("placement", placement_json(data.placement))
        .put("rank", Json::Double(data.rank))
        .put("urlString", Json::string(&data.url_string))
        .put_some("pinnedURLString", some_string(&data.pinned_url_string))
        .put_some("title", some_string(&data.title))
        .put_some("userTitleOverride", some_string(&data.user_title_override))
        .put_some("faviconURLString", some_string(&data.favicon_url_string))
        .put_some("lastActivityAt", some_string(&data.last_activity_at))
        .put_some("pinnedFolderID", some_string(&data.pinned_folder_id))
        .build()
}

pub fn folder_payload(value: &Value) -> Decoded<CoreSyncFolderPayload> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncFolderPayload {
        space_id: keys.decode("spaceID", string)?,
        parent_folder_id: keys.decode_if_present("parentFolderID", string)?,
        title: keys.decode("title", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
        rank: keys.decode("rank", double)?,
        is_expanded: keys.decode_if_present("isExpanded", boolean)?,
    })
}

/// Every key, a missing value as null; the state only when the account has one.
pub fn folder_payload_json(data: &CoreSyncFolderPayload) -> Json {
    Object::new()
        .put("spaceID", Json::string(&data.space_id))
        .put("parentFolderID", Json::optional_string(data.parent_folder_id.as_deref()))
        .put("title", Json::string(&data.title))
        .put("systemImageName", Json::optional_string(data.system_image_name.as_deref()))
        .put("rank", Json::Double(data.rank))
        .put_some("isExpanded", data.is_expanded.map(Json::Bool))
        .build()
}

pub fn change(value: &Value) -> Decoded<CoreSyncChange> {
    let keys = Keyed::of(value)?;
    let entity_type = keys.decode("entityType", entity_type)?;
    let entity_id = keys.decode("entityID", string)?;
    let op = match keys.decode("op", string)?.as_str() {
        "upsert" => CoreSyncOp::Upsert,
        "delete" => CoreSyncOp::Delete,
        _ => return error("unknown op"),
    };
    let mut change = CoreSyncChange::deleted(entity_type, &entity_id);
    change.op = op;
    match entity_type {
        CoreSyncEntityType::Space => change.space_data = keys.decode_if_present("data", space_payload)?,
        CoreSyncEntityType::Tab => change.tab_data = keys.decode_if_present("data", tab_payload)?,
        CoreSyncEntityType::Folder => change.folder_data = keys.decode_if_present("data", folder_payload)?,
    }
    Ok(change)
}

pub fn change_json(change: &CoreSyncChange) -> Json {
    let data = match change.entity_type {
        CoreSyncEntityType::Space => change.space_data.as_ref().map(space_payload_json),
        CoreSyncEntityType::Tab => change.tab_data.as_ref().map(tab_payload_json),
        CoreSyncEntityType::Folder => change.folder_data.as_ref().map(folder_payload_json),
    };
    Object::new()
        .put("entityType", entity_type_json(change.entity_type))
        .put("entityID", Json::string(&change.entity_id))
        .put("op", Json::string(if change.op == CoreSyncOp::Upsert { "upsert" } else { "delete" }))
        .put_some("data", data)
        .build()
}

// MARK: - Version 3

fn present_string(keys: &Keyed, key: &str) -> Decoded<Option<String>> {
    if keys.contains(key) { keys.decode(key, string).map(Some) } else { Ok(None) }
}

fn patch(keys: &Keyed, key: &str) -> Decoded<CorePatch> {
    match keys.0.get(key) {
        None => Ok(CorePatch::Unchanged),
        Some(Value::Null) => Ok(CorePatch::Clear),
        Some(value) => string(value).map(|value| CorePatch::Set { value }),
    }
}

fn put_patch(object: Object, key: &str, patch: &CorePatch) -> Object {
    match patch {
        CorePatch::Unchanged => object,
        CorePatch::Set { value } => object.put(key, Json::string(value)),
        CorePatch::Clear => object.put(key, Json::Null),
    }
}

pub fn space_create(value: &Value) -> Decoded<CoreSyncSpaceCreate> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncSpaceCreate {
        title: keys.decode("title", string)?,
        system_image_name: keys.decode("systemImageName", string)?,
        is_pinned_section_collapsed: keys.decode("isPinnedSectionCollapsed", boolean)?,
        selected_tab_id: keys.decode_if_present("selectedTabID", string)?,
    })
}

pub fn space_create_json(data: &CoreSyncSpaceCreate) -> Json {
    Object::new()
        .put("title", Json::string(&data.title))
        .put("systemImageName", Json::string(&data.system_image_name))
        .put("isPinnedSectionCollapsed", Json::Bool(data.is_pinned_section_collapsed))
        .put_some("selectedTabID", some_string(&data.selected_tab_id))
        .build()
}

pub fn tab_create(value: &Value) -> Decoded<CoreSyncTabCreate> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncTabCreate {
        space_id: keys.decode("spaceID", string)?,
        placement: keys.decode("placement", placement)?,
        url_string: keys.decode("urlString", string)?,
        pinned_url_string: keys.decode_if_present("pinnedURLString", string)?,
        title: keys.decode_if_present("title", string)?,
        user_title_override: keys.decode_if_present("userTitleOverride", string)?,
        favicon_url_string: keys.decode_if_present("faviconURLString", string)?,
        last_activity_at: keys.decode_if_present("lastActivityAt", string)?,
    })
}

fn tab_create_object(data: &CoreSyncTabCreate) -> Object {
    Object::new()
        .put("spaceID", Json::string(&data.space_id))
        .put("placement", placement_json(data.placement))
        .put("urlString", Json::string(&data.url_string))
        .put_some("pinnedURLString", some_string(&data.pinned_url_string))
        .put_some("title", some_string(&data.title))
        .put_some("userTitleOverride", some_string(&data.user_title_override))
        .put_some("faviconURLString", some_string(&data.favicon_url_string))
        .put_some("lastActivityAt", some_string(&data.last_activity_at))
}

pub fn space_patch(value: &Value) -> Decoded<CoreSyncSpacePatch> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncSpacePatch {
        title: present_string(&keys, "title")?,
        system_image_name: present_string(&keys, "systemImageName")?,
        is_pinned_section_collapsed: if keys.contains("isPinnedSectionCollapsed") {
            Some(keys.decode("isPinnedSectionCollapsed", boolean)?)
        } else {
            None
        },
        selected_tab_id: patch(&keys, "selectedTabID")?,
    })
}

pub fn space_patch_json(fields: &CoreSyncSpacePatch) -> Json {
    let object = Object::new()
        .put_some("title", some_string(&fields.title))
        .put_some("systemImageName", some_string(&fields.system_image_name))
        .put_some("isPinnedSectionCollapsed", fields.is_pinned_section_collapsed.map(Json::Bool));
    put_patch(object, "selectedTabID", &fields.selected_tab_id).build()
}

pub fn tab_patch(value: &Value) -> Decoded<CoreSyncTabPatch> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncTabPatch {
        url_string: present_string(&keys, "urlString")?,
        pinned_url_string: patch(&keys, "pinnedURLString")?,
        title: patch(&keys, "title")?,
        user_title_override: patch(&keys, "userTitleOverride")?,
        favicon_url_string: patch(&keys, "faviconURLString")?,
        last_activity_at: patch(&keys, "lastActivityAt")?,
    })
}

pub fn tab_patch_json(fields: &CoreSyncTabPatch) -> Json {
    let mut object = Object::new().put_some("urlString", some_string(&fields.url_string));
    object = put_patch(object, "pinnedURLString", &fields.pinned_url_string);
    object = put_patch(object, "title", &fields.title);
    object = put_patch(object, "userTitleOverride", &fields.user_title_override);
    object = put_patch(object, "faviconURLString", &fields.favicon_url_string);
    put_patch(object, "lastActivityAt", &fields.last_activity_at).build()
}

fn kind<'a>(keys: &Keyed<'a>) -> Decoded<&'a str> {
    keys.decode("kind", |value| strict_raw(value, &["create", "patch", "move", "delete"]))
}

pub fn semantic_operation(value: &Value) -> Decoded<CoreSemanticOperation> {
    let keys = Keyed::of(value)?;
    let kind = kind(&keys)?;
    let entity = keys.decode("entityType", entity_type)?;
    let before_id = || keys.decode_if_present("beforeID", string);
    let after_id = || keys.decode_if_present("afterID", string);
    let id = || keys.decode("entityID", string);
    Ok(match (kind, entity) {
        (_, CoreSyncEntityType::Folder) => return error("protocol version 3 has no folders"),
        ("create", CoreSyncEntityType::Space) => CoreSemanticOperation::CreateSpace {
            id: id()?,
            data: keys.decode("data", space_create)?,
            before_id: before_id()?,
            after_id: after_id()?,
        },
        ("create", CoreSyncEntityType::Tab) => CoreSemanticOperation::CreateTab {
            id: id()?,
            data: keys.decode("data", tab_create)?,
            before_id: before_id()?,
            after_id: after_id()?,
        },
        ("patch", CoreSyncEntityType::Space) => {
            CoreSemanticOperation::PatchSpace { id: id()?, fields: keys.decode("fields", space_patch)? }
        }
        ("patch", CoreSyncEntityType::Tab) => {
            CoreSemanticOperation::PatchTab { id: id()?, fields: keys.decode("fields", tab_patch)? }
        }
        ("move", CoreSyncEntityType::Space) => CoreSemanticOperation::MoveSpaces {
            ids: keys.decode("entityIDs", strings)?,
            before_id: before_id()?,
            after_id: after_id()?,
        },
        ("move", CoreSyncEntityType::Tab) => CoreSemanticOperation::MoveTabs {
            ids: keys.decode("entityIDs", strings)?,
            destination: keys.decode("destination", |value| {
                let keys = Keyed::of(value)?;
                Ok(CoreSyncTabDestination {
                    space_id: keys.decode("spaceID", string)?,
                    placement: keys.decode("placement", placement)?,
                })
            })?,
            before_id: before_id()?,
            after_id: after_id()?,
        },
        ("delete", CoreSyncEntityType::Space) => CoreSemanticOperation::DeleteSpace { id: id()? },
        _ => CoreSemanticOperation::DeleteTab { id: id()? },
    })
}

pub fn semantic_operation_json(operation: &CoreSemanticOperation) -> Json {
    let head = |kind: &str, entity: CoreSyncEntityType| {
        Object::new().put("kind", Json::string(kind)).put("entityType", entity_type_json(entity))
    };
    let anchors = |object: Object, before: &Option<String>, after: &Option<String>| {
        object.put_some("beforeID", some_string(before)).put_some("afterID", some_string(after))
    };
    match operation {
        CoreSemanticOperation::CreateSpace { id, data, before_id, after_id } => anchors(
            head("create", CoreSyncEntityType::Space)
                .put("entityID", Json::string(id))
                .put("data", space_create_json(data)),
            before_id,
            after_id,
        )
        .build(),
        CoreSemanticOperation::CreateTab { id, data, before_id, after_id } => anchors(
            head("create", CoreSyncEntityType::Tab)
                .put("entityID", Json::string(id))
                .put("data", tab_create_object(data).build()),
            before_id,
            after_id,
        )
        .build(),
        CoreSemanticOperation::PatchSpace { id, fields } => head("patch", CoreSyncEntityType::Space)
            .put("entityID", Json::string(id))
            .put("fields", space_patch_json(fields))
            .build(),
        CoreSemanticOperation::PatchTab { id, fields } => head("patch", CoreSyncEntityType::Tab)
            .put("entityID", Json::string(id))
            .put("fields", tab_patch_json(fields))
            .build(),
        CoreSemanticOperation::MoveSpaces { ids, before_id, after_id } => {
            anchors(head("move", CoreSyncEntityType::Space).put("entityIDs", Json::strings(ids)), before_id, after_id)
                .build()
        }
        CoreSemanticOperation::MoveTabs { ids, destination, before_id, after_id } => anchors(
            head("move", CoreSyncEntityType::Tab).put("entityIDs", Json::strings(ids)).put(
                "destination",
                Object::new()
                    .put("spaceID", Json::string(&destination.space_id))
                    .put("placement", placement_json(destination.placement))
                    .build(),
            ),
            before_id,
            after_id,
        )
        .build(),
        CoreSemanticOperation::DeleteSpace { id } => {
            head("delete", CoreSyncEntityType::Space).put("entityID", Json::string(id)).build()
        }
        CoreSemanticOperation::DeleteTab { id } => {
            head("delete", CoreSyncEntityType::Tab).put("entityID", Json::string(id)).build()
        }
    }
}

// MARK: - Version 4

pub fn entity_ref(value: &Value) -> Decoded<CoreSyncEntityRef> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncEntityRef {
        entity_type: keys.decode("entityType", entity_type)?,
        entity_id: keys.decode("entityID", string)?,
    })
}

pub fn entity_ref_json(reference: &CoreSyncEntityRef) -> Json {
    Object::new()
        .put("entityType", entity_type_json(reference.entity_type))
        .put("entityID", Json::string(&reference.entity_id))
        .build()
}

pub fn folder_tab_create(value: &Value) -> Decoded<CoreSyncFolderTabCreate> {
    let base = tab_create(value)?;
    let pinned_folder_id = Keyed::of(value)?.decode_optional("pinnedFolderID", string)?;
    if base.placement != CoreTabPlacement::SpacePinned && pinned_folder_id.is_some() {
        return error("only pinned tabs can belong to folders");
    }
    Ok(CoreSyncFolderTabCreate { base, pinned_folder_id })
}

pub fn folder_tab_create_json(data: &CoreSyncFolderTabCreate) -> Json {
    tab_create_object(&data.base).put("pinnedFolderID", Json::optional_string(data.pinned_folder_id.as_deref())).build()
}

pub fn folder_create(value: &Value) -> Decoded<CoreSyncFolderCreate> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncFolderCreate {
        space_id: keys.decode("spaceID", string)?,
        parent_folder_id: keys.decode_optional("parentFolderID", string)?,
        title: keys.decode("title", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
        is_expanded: keys.decode_if_present("isExpanded", boolean)?,
    })
}

pub fn folder_create_json(data: &CoreSyncFolderCreate) -> Json {
    Object::new()
        .put("spaceID", Json::string(&data.space_id))
        .put("parentFolderID", Json::optional_string(data.parent_folder_id.as_deref()))
        .put("title", Json::string(&data.title))
        .put("systemImageName", Json::optional_string(data.system_image_name.as_deref()))
        .put_some("isExpanded", data.is_expanded.map(Json::Bool))
        .build()
}

pub fn folder_patch(value: &Value) -> Decoded<CoreSyncFolderPatch> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncFolderPatch {
        title: present_string(&keys, "title")?,
        system_image_name: patch(&keys, "systemImageName")?,
        is_expanded: keys.decode_if_present("isExpanded", boolean)?,
        is_expanded_if_unset: keys.decode_if_present("isExpandedIfUnset", boolean)?,
    })
}

pub fn folder_patch_json(fields: &CoreSyncFolderPatch) -> Json {
    put_patch(Object::new().put_some("title", some_string(&fields.title)), "systemImageName", &fields.system_image_name)
        .put_some("isExpanded", fields.is_expanded.map(Json::Bool))
        .put_some("isExpandedIfUnset", fields.is_expanded_if_unset.map(Json::Bool))
        .build()
}

pub fn folder_destination(value: &Value) -> Decoded<CoreSyncFolderDestination> {
    let keys = Keyed::of(value)?;
    match keys.decode("kind", |value| strict_raw(value, &["spaces", "tabs"]))? {
        "spaces" => Ok(CoreSyncFolderDestination::Spaces),
        _ => {
            let placement = keys.decode("placement", placement)?;
            let folder = keys.decode_optional("pinnedFolderID", string)?;
            if placement != CoreTabPlacement::SpacePinned && folder.is_some() {
                return error("only pinned lists can have a folder parent");
            }
            Ok(CoreSyncFolderDestination::Tabs {
                space_id: keys.decode("spaceID", string)?,
                placement,
                pinned_folder_id: folder,
            })
        }
    }
}

pub fn folder_destination_json(destination: &CoreSyncFolderDestination) -> Json {
    match destination {
        CoreSyncFolderDestination::Spaces => Object::new().put("kind", Json::string("spaces")).build(),
        CoreSyncFolderDestination::Tabs { space_id, placement, pinned_folder_id } => Object::new()
            .put("kind", Json::string("tabs"))
            .put("spaceID", Json::string(space_id))
            .put("placement", placement_json(*placement))
            .put("pinnedFolderID", Json::optional_string(pinned_folder_id.as_deref()))
            .build(),
    }
}

pub fn folder_operation(value: &Value) -> Decoded<CoreFolderOperation> {
    let keys = Keyed::of(value)?;
    let kind = kind(&keys)?;
    let before = keys.decode_if_present("before", entity_ref)?;
    let after = keys.decode_if_present("after", entity_ref)?;
    if kind == "move" {
        return Ok(CoreFolderOperation::Move {
            items: keys.decode("items", |value| array(value, entity_ref))?,
            destination: keys.decode("destination", folder_destination)?,
            before,
            after,
        });
    }
    let entity = keys.decode("entityType", entity_type)?;
    let id = keys.decode("entityID", string)?;
    Ok(match (kind, entity) {
        ("create", CoreSyncEntityType::Space) => {
            CoreFolderOperation::CreateSpace { id, data: keys.decode("data", space_create)?, before, after }
        }
        ("create", CoreSyncEntityType::Tab) => {
            CoreFolderOperation::CreateTab { id, data: keys.decode("data", folder_tab_create)?, before, after }
        }
        ("create", CoreSyncEntityType::Folder) => {
            CoreFolderOperation::CreateFolder { id, data: keys.decode("data", folder_create)?, before, after }
        }
        ("patch", CoreSyncEntityType::Space) => {
            CoreFolderOperation::PatchSpace { id, fields: keys.decode("fields", space_patch)? }
        }
        ("patch", CoreSyncEntityType::Tab) => {
            CoreFolderOperation::PatchTab { id, fields: keys.decode("fields", tab_patch)? }
        }
        ("patch", CoreSyncEntityType::Folder) => {
            CoreFolderOperation::PatchFolder { id, fields: keys.decode("fields", folder_patch)? }
        }
        ("delete", CoreSyncEntityType::Space) => CoreFolderOperation::DeleteSpace { id },
        ("delete", CoreSyncEntityType::Tab) => CoreFolderOperation::DeleteTab { id },
        _ => CoreFolderOperation::DeleteFolder { id },
    })
}

pub fn folder_operation_json(operation: &CoreFolderOperation) -> Json {
    let identify = |kind: &str, entity: CoreSyncEntityType, id: &str| {
        Object::new()
            .put("kind", Json::string(kind))
            .put("entityType", entity_type_json(entity))
            .put("entityID", Json::string(id))
    };
    let anchors = |object: Object, before: &Option<CoreSyncEntityRef>, after: &Option<CoreSyncEntityRef>| {
        object
            .put_some("before", before.as_ref().map(entity_ref_json))
            .put_some("after", after.as_ref().map(entity_ref_json))
    };
    match operation {
        CoreFolderOperation::CreateSpace { id, data, before, after } => anchors(
            identify("create", CoreSyncEntityType::Space, id).put("data", space_create_json(data)),
            before,
            after,
        )
        .build(),
        CoreFolderOperation::CreateTab { id, data, before, after } => anchors(
            identify("create", CoreSyncEntityType::Tab, id).put("data", folder_tab_create_json(data)),
            before,
            after,
        )
        .build(),
        CoreFolderOperation::CreateFolder { id, data, before, after } => anchors(
            identify("create", CoreSyncEntityType::Folder, id).put("data", folder_create_json(data)),
            before,
            after,
        )
        .build(),
        CoreFolderOperation::PatchSpace { id, fields } => {
            identify("patch", CoreSyncEntityType::Space, id).put("fields", space_patch_json(fields)).build()
        }
        CoreFolderOperation::PatchTab { id, fields } => {
            identify("patch", CoreSyncEntityType::Tab, id).put("fields", tab_patch_json(fields)).build()
        }
        CoreFolderOperation::PatchFolder { id, fields } => {
            identify("patch", CoreSyncEntityType::Folder, id).put("fields", folder_patch_json(fields)).build()
        }
        CoreFolderOperation::DeleteSpace { id } => identify("delete", CoreSyncEntityType::Space, id).build(),
        CoreFolderOperation::DeleteTab { id } => identify("delete", CoreSyncEntityType::Tab, id).build(),
        CoreFolderOperation::DeleteFolder { id } => identify("delete", CoreSyncEntityType::Folder, id).build(),
        CoreFolderOperation::Move { items, destination, before, after } => anchors(
            Object::new()
                .put("kind", Json::string("move"))
                .put("items", Json::Array(items.iter().map(entity_ref_json).collect()))
                .put("destination", folder_destination_json(destination)),
            before,
            after,
        )
        .build(),
    }
}

// MARK: - Version 5

pub fn expiry_operation(value: &Value) -> Decoded<CoreSyncExpiryOperation> {
    let keys = Keyed::of(value)?;
    if keys.decode("kind", string)? != "expire" || keys.decode("entityType", string)? != "tab" {
        return error("not an expiry");
    }
    let operation = CoreSyncExpiryOperation {
        entity_id: keys.decode("entityID", string)?,
        expected_server_seq: keys.decode("expectedServerSeq", integer)?,
        inactive_for_seconds: keys.decode("inactiveForSeconds", integer)?,
    };
    expiry::validate_operation(&operation).map_or_else(|_| error("invalid expiry"), |()| Ok(operation))
}

pub fn expiry_operation_json(operation: &CoreSyncExpiryOperation) -> Json {
    Object::new()
        .put("kind", Json::string("expire"))
        .put("entityType", Json::string("tab"))
        .put("entityID", Json::string(&operation.entity_id))
        .put("expectedServerSeq", Json::Int(operation.expected_server_seq))
        .put("inactiveForSeconds", Json::Int(operation.inactive_for_seconds))
        .build()
}

// MARK: - Version 6

fn tint(value: &Value) -> Decoded<CoreBoostTint> {
    let keys = Keyed::of(value)?;
    Ok(CoreBoostTint {
        hue: keys.decode("hue", double)?,
        saturation: keys.decode("saturation", double)?,
        secondary_hue_offset: keys.decode("secondaryHueOffset", double)?,
    })
}

/// Each field read on its own; an unreadable one takes its default.
pub fn boost_colors(value: &Value) -> Decoded<CoreBoostColors> {
    let keys = Keyed::of(value)?;
    Ok(CoreBoostColors {
        tint: keys.lenient("tint", tint),
        inverts_lightness: keys.lenient("invertsLightness", boolean).unwrap_or(false),
        contrast: keys.lenient("contrast", double).unwrap_or(1.0),
        brightness: keys.lenient("brightness", double).unwrap_or(1.0),
        original_saturation: keys.lenient("originalSaturation", double).unwrap_or(0.0),
    })
}

pub fn boost_colors_json(colors: &CoreBoostColors) -> Json {
    Object::new()
        .put_some(
            "tint",
            colors.tint.as_ref().map(|tint| {
                Object::new()
                    .put("hue", Json::Double(tint.hue))
                    .put("saturation", Json::Double(tint.saturation))
                    .put("secondaryHueOffset", Json::Double(tint.secondary_hue_offset))
                    .build()
            }),
        )
        .put("invertsLightness", Json::Bool(colors.inverts_lightness))
        .put("contrast", Json::Double(colors.contrast))
        .put("brightness", Json::Double(colors.brightness))
        .put("originalSaturation", Json::Double(colors.original_saturation))
        .build()
}

/// Reads each field on its own, so a field a later version shapes differently drops alone.
pub fn boost_style(value: &Value) -> Decoded<CoreSyncBoostStyle> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncBoostStyle {
        colors: keys.lenient("colors", boost_colors),
        font_family: keys.lenient("fontFamily", string),
        text_case: keys.lenient("textCase", string).and_then(|raw| CoreBoostTextCase::from_raw(&raw)),
        text_zoom: keys.lenient("textZoom", double),
    })
}

pub fn boost_style_json(style: &CoreSyncBoostStyle) -> Json {
    Object::new()
        .put_some("colors", style.colors.as_ref().map(boost_colors_json))
        .put_some("fontFamily", some_string(&style.font_family))
        .put_some("textCase", style.text_case.map(|case| Json::string(case.raw())))
        .put_some("textZoom", some_double(style.text_zoom))
        .build()
}

pub fn boost_record(value: &Value) -> Decoded<CoreSyncBoostRecord> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncBoostRecord {
        host: keys.decode("host", string)?,
        is_enabled: keys.decode("isEnabled", boolean)?,
        css: keys.decode("css", string)?,
        java_script: keys.decode("javaScript", string)?,
        zapped_selectors: keys.decode("zappedSelectors", strings)?,
        title: keys.decode_if_present("title", string)?,
        style: keys.decode_if_present("style", boost_style)?,
    })
}

pub fn boost_record_json(record: &CoreSyncBoostRecord) -> Json {
    Object::new()
        .put("host", Json::string(&record.host))
        .put("isEnabled", Json::Bool(record.is_enabled))
        .put("css", Json::string(&record.css))
        .put("javaScript", Json::string(&record.java_script))
        .put("zappedSelectors", Json::strings(&record.zapped_selectors))
        .put_some("title", some_string(&record.title))
        .put_some("style", record.style.as_ref().map(boost_style_json))
        .build()
}

pub fn boost_operation(value: &Value) -> Decoded<CoreSyncBoostOperation> {
    let keys = Keyed::of(value)?;
    if keys.decode("entityType", string)? != BOOST_ENTITY_TYPE {
        return error("not a boost");
    }
    let id = keys.decode("entityID", string)?;
    let operation = match keys.decode("kind", string)?.as_str() {
        "upsert" => CoreSyncBoostOperation::Upsert { id, record: keys.decode("data", boost_record)? },
        "delete" => CoreSyncBoostOperation::Delete { id },
        _ => return error("unknown boost operation"),
    };
    boosts::validate_operation(&operation).map_or_else(|_| error("invalid boost"), |()| Ok(operation))
}

pub fn boost_operation_json(operation: &CoreSyncBoostOperation) -> Json {
    match operation {
        CoreSyncBoostOperation::Upsert { id, record } => Object::new()
            .put("kind", Json::string("upsert"))
            .put("entityType", Json::string(BOOST_ENTITY_TYPE))
            .put("entityID", Json::string(id))
            .put("data", boost_record_json(record))
            .build(),
        CoreSyncBoostOperation::Delete { id } => Object::new()
            .put("kind", Json::string("delete"))
            .put("entityType", Json::string(BOOST_ENTITY_TYPE))
            .put("entityID", Json::string(id))
            .build(),
    }
}

// MARK: - Version 7

pub fn mobile_tab_record(value: &Value) -> Decoded<CoreSyncMobileTabRecord> {
    let keys = Keyed::of(value)?;
    let url_string = keys.decode("urlString", string)?;
    let title = keys.decode_if_present("title", string)?;
    let Some(created_at) = mobile_tabs::date(&keys.decode("createdAt", string)?) else {
        return error("invalid creation date");
    };
    let last_activity_at = keys.decode_if_present("lastActivityAt", string)?.as_deref().and_then(mobile_tabs::date);
    Ok(CoreSyncMobileTabRecord { url_string, title, created_at, last_activity_at })
}

pub fn mobile_tab_record_json(record: &CoreSyncMobileTabRecord) -> Json {
    Object::new()
        .put("urlString", Json::string(&record.url_string))
        .put_some("title", some_string(&record.title))
        .put("createdAt", Json::String(mobile_tabs::date_string(record.created_at)))
        .put_some("lastActivityAt", record.last_activity_at.map(|date| Json::String(mobile_tabs::date_string(date))))
        .build()
}

pub fn mobile_tab_operation(value: &Value) -> Decoded<CoreSyncMobileTabOperation> {
    let keys = Keyed::of(value)?;
    if keys.decode("entityType", string)? != MOBILE_TAB_ENTITY_TYPE {
        return error("not a mobile tab");
    }
    let id = keys.decode("entityID", string)?;
    let operation = match keys.decode("kind", string)?.as_str() {
        "upsert" => CoreSyncMobileTabOperation::Upsert { id, record: keys.decode("data", mobile_tab_record)? },
        "delete" => CoreSyncMobileTabOperation::Delete { id },
        _ => return error("unknown mobile tab operation"),
    };
    mobile_tabs::validate_operation(&operation).map_or_else(|_| error("invalid mobile tab"), |()| Ok(operation))
}

pub fn mobile_tab_operation_json(operation: &CoreSyncMobileTabOperation) -> Json {
    match operation {
        CoreSyncMobileTabOperation::Upsert { id, record } => Object::new()
            .put("kind", Json::string("upsert"))
            .put("entityType", Json::string(MOBILE_TAB_ENTITY_TYPE))
            .put("entityID", Json::string(id))
            .put("data", mobile_tab_record_json(record))
            .build(),
        CoreSyncMobileTabOperation::Delete { id } => Object::new()
            .put("kind", Json::string("delete"))
            .put("entityType", Json::string(MOBILE_TAB_ENTITY_TYPE))
            .put("entityID", Json::string(id))
            .build(),
    }
}

pub fn mobile_tab_entry(value: &Value) -> Decoded<CoreSyncMobileTabEntry> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncMobileTabEntry { id: keys.decode("id", string)?, record: keys.decode("record", mobile_tab_record)? })
}

pub fn mobile_tab_entry_json(entry: &CoreSyncMobileTabEntry) -> Json {
    Object::new().put("id", Json::string(&entry.id)).put("record", mobile_tab_record_json(&entry.record)).build()
}

// MARK: - Queue rows

/// Why a stored queue row cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueRowError {
    UnsupportedProtocolVersion(i64),
    InvalidMutationIdentity,
    Invalid(String),
}

fn mutation_parts<'a>(value: &'a Value) -> Decoded<(String, &'a Value, Keyed<'a>)> {
    let keys = Keyed::of(value)?;
    Ok((keys.decode("id", string)?, value, keys))
}

/// The row a stored payload of `version` holds, checked as the store checks it.
pub fn queued_mutation(version: i64, payload: &[u8]) -> Result<CoreQueuedMutation, QueueRowError> {
    let invalid = |error: json::DecodeError| QueueRowError::Invalid(error.0);
    let mutation_error = |error: InvalidMutation| match error {
        InvalidMutation::Identity => QueueRowError::InvalidMutationIdentity,
        InvalidMutation::Content => QueueRowError::Invalid("invalid mutation".into()),
    };
    if !(2..=7).contains(&version) {
        return Err(QueueRowError::UnsupportedProtocolVersion(version));
    }
    let value = json::parse(payload).map_err(invalid)?;
    let (id, _, keys) = mutation_parts(&value).map_err(invalid)?;
    Ok(match version {
        2 => CoreQueuedMutation::Legacy {
            id,
            changes: keys.decode("changes", |value| array(value, change)).map_err(invalid)?,
        },
        3 => CoreQueuedMutation::Semantic {
            id,
            operations: keys.decode("operations", |value| array(value, semantic_operation)).map_err(invalid)?,
        },
        4 => CoreQueuedMutation::Folders {
            id,
            operations: keys.decode("operations", |value| array(value, folder_operation)).map_err(invalid)?,
        },
        5 => {
            let operations = keys.decode("operations", |value| array(value, expiry_operation)).map_err(invalid)?;
            expiry::validate_mutation(&id, &operations).map_err(mutation_error)?;
            CoreQueuedMutation::Expiry { id, operations }
        }
        6 => {
            let operations = keys.decode("operations", |value| array(value, boost_operation)).map_err(invalid)?;
            boosts::validate_mutation(&id, &operations).map_err(mutation_error)?;
            CoreQueuedMutation::Boosts { id, operations }
        }
        _ => {
            let operations = keys.decode("operations", |value| array(value, mobile_tab_operation)).map_err(invalid)?;
            mobile_tabs::validate_mutation(&id, &operations).map_err(mutation_error)?;
            CoreQueuedMutation::MobileTabs { id, operations }
        }
    })
}

/// The payload a row stores: `{"id":…, "changes"|"operations":…}`. Expiry rows keep sorted keys and
/// unescaped slashes, as Swift stored them.
pub fn queued_mutation_json(mutation: &CoreQueuedMutation) -> Json {
    let (key, items) = match mutation {
        CoreQueuedMutation::Legacy { changes, .. } => ("changes", changes.iter().map(change_json).collect()),
        CoreQueuedMutation::Semantic { operations, .. } => {
            ("operations", operations.iter().map(semantic_operation_json).collect())
        }
        CoreQueuedMutation::Folders { operations, .. } => {
            ("operations", operations.iter().map(folder_operation_json).collect())
        }
        CoreQueuedMutation::Expiry { operations, .. } => {
            ("operations", operations.iter().map(expiry_operation_json).collect())
        }
        CoreQueuedMutation::Boosts { operations, .. } => {
            ("operations", operations.iter().map(boost_operation_json).collect())
        }
        CoreQueuedMutation::MobileTabs { operations, .. } => {
            ("operations", operations.iter().map(mobile_tab_operation_json).collect())
        }
    };
    Object::new().put("id", Json::string(mutation.id())).put(key, Json::Array(items)).build()
}

pub fn queued_mutation_format(mutation: &CoreQueuedMutation) -> json::Format {
    if matches!(mutation, CoreQueuedMutation::Expiry { .. }) {
        json::Format::SORTED_UNESCAPED
    } else {
        json::Format::DEFAULT
    }
}

// MARK: - Events

pub fn event_space_data(value: &Value) -> Decoded<CoreSyncEventSpaceData> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncEventSpaceData {
        id: keys.decode("id", string)?,
        title: keys.decode_if_present("title", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
        rank: keys.decode_if_present("rank", double)?,
        is_pinned_section_collapsed: keys.decode_if_present("isPinnedSectionCollapsed", boolean)?,
        selected_tab_id: keys.decode_if_present("selectedTabID", string)?,
    })
}

pub fn event_tab_data(value: &Value) -> Decoded<CoreSyncEventTabData> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncEventTabData {
        id: keys.decode("id", string)?,
        space_id: keys.decode_if_present("spaceID", string)?,
        placement: keys.decode_if_present("placement", placement)?,
        rank: keys.decode_if_present("rank", double)?,
        url_string: keys.decode_if_present("urlString", string)?,
        pinned_url_string: keys.decode_if_present("pinnedURLString", string)?,
        title: keys.decode_if_present("title", string)?,
        user_title_override: keys.decode_if_present("userTitleOverride", string)?,
        favicon_url_string: keys.decode_if_present("faviconURLString", string)?,
        last_activity_at: keys.decode_if_present("lastActivityAt", string)?,
        pinned_folder_id: keys.decode_if_present("pinnedFolderID", string)?,
    })
}

pub fn event_tab_data_json(data: &CoreSyncEventTabData) -> Json {
    Object::new()
        .put("id", Json::string(&data.id))
        .put_some("spaceID", some_string(&data.space_id))
        .put_some("placement", data.placement.map(placement_json))
        .put_some("rank", some_double(data.rank))
        .put_some("urlString", some_string(&data.url_string))
        .put_some("pinnedURLString", some_string(&data.pinned_url_string))
        .put_some("title", some_string(&data.title))
        .put_some("userTitleOverride", some_string(&data.user_title_override))
        .put_some("faviconURLString", some_string(&data.favicon_url_string))
        .put_some("lastActivityAt", some_string(&data.last_activity_at))
        .put_some("pinnedFolderID", some_string(&data.pinned_folder_id))
        .build()
}

pub fn event_folder_data(value: &Value) -> Decoded<CoreSyncEventFolderData> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncEventFolderData {
        id: keys.decode("id", string)?,
        space_id: keys.decode_if_present("spaceID", string)?,
        parent_folder_id: keys.decode_if_present("parentFolderID", string)?,
        title: keys.decode_if_present("title", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
        rank: keys.decode_if_present("rank", double)?,
        is_expanded: keys.decode_if_present("isExpanded", boolean)?,
    })
}

pub fn event_boost_data(value: &Value) -> Decoded<CoreSyncEventBoostData> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncEventBoostData {
        id: keys.decode("id", string)?,
        host: keys.decode_if_present("host", string)?,
        is_enabled: keys.decode_if_present("isEnabled", boolean)?,
        css: keys.decode_if_present("css", string)?,
        java_script: keys.decode_if_present("javaScript", string)?,
        zapped_selectors: keys.decode_if_present("zappedSelectors", strings)?,
        title: keys.decode_if_present("title", string)?,
        style: keys.decode_if_present("style", boost_style)?,
    })
}

pub fn event_mobile_tab_data(value: &Value) -> Decoded<CoreSyncEventMobileTabData> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncEventMobileTabData {
        id: keys.decode("id", string)?,
        url_string: keys.decode_if_present("urlString", string)?,
        title: keys.decode_if_present("title", string)?,
        created_at: keys.decode_if_present("createdAt", string)?,
        last_activity_at: keys.decode_if_present("lastActivityAt", string)?,
    })
}

pub fn auto_archive(value: &Value) -> Decoded<CoreSyncAutoArchive> {
    let keys = Keyed::of(value)?;
    Ok(CoreSyncAutoArchive {
        archived_at: keys.decode("archivedAt", string)?,
        source_server_seq: keys.decode("sourceServerSeq", integer)?,
        tab: keys.decode("tab", event_tab_data)?,
    })
}

pub fn auto_archive_json(recovery: &CoreSyncAutoArchive) -> Json {
    Object::new()
        .put("archivedAt", Json::string(&recovery.archived_at))
        .put("sourceServerSeq", Json::Int(recovery.source_server_seq))
        .put("tab", event_tab_data_json(&recovery.tab))
        .build()
}

/// An event; its envelope, never the presence of a field, names the payload.
pub fn event(value: &Value) -> Decoded<CoreSyncEvent> {
    let keys = Keyed::of(value)?;
    let server_seq = keys.decode("serverSeq", integer)?;
    let device_id = keys.decode_if_present("deviceID", string)?;
    let entity_type = keys.decode("entityType", string)?;
    let entity_id = keys.decode("entityID", string)?;
    let op = keys.decode("op", string)?;
    let created_at = keys.decode("createdAt", string)?;
    let data = if op == "delete" {
        keys.decode("data", |value| {
            let keys = Keyed::of(value)?;
            Ok(CoreSyncEventData::Deleted {
                id: keys.decode("id", string)?,
                auto_archive: keys.decode_if_present("autoArchive", auto_archive)?,
            })
        })?
    } else {
        match entity_type.as_str() {
            "space" => CoreSyncEventData::Space { data: keys.decode("data", event_space_data)? },
            "tab" => CoreSyncEventData::Tab { data: keys.decode("data", event_tab_data)? },
            "folder" => CoreSyncEventData::Folder { data: keys.decode("data", event_folder_data)? },
            BOOST_ENTITY_TYPE => CoreSyncEventData::Boost { data: keys.decode("data", event_boost_data)? },
            MOBILE_TAB_ENTITY_TYPE => {
                CoreSyncEventData::MobileTab { data: keys.decode("data", event_mobile_tab_data)? }
            }
            _ => CoreSyncEventData::Unknown,
        }
    };
    Ok(CoreSyncEvent { server_seq, device_id, entity_type, entity_id, op, data, created_at })
}

pub fn event_json(event: &CoreSyncEvent) -> Json {
    let data = match &event.data {
        CoreSyncEventData::Space { data } => Object::new()
            .put("id", Json::string(&data.id))
            .put_some("title", some_string(&data.title))
            .put_some("systemImageName", some_string(&data.system_image_name))
            .put_some("rank", some_double(data.rank))
            .put_some("isPinnedSectionCollapsed", data.is_pinned_section_collapsed.map(Json::Bool))
            .put_some("selectedTabID", some_string(&data.selected_tab_id))
            .build(),
        CoreSyncEventData::Tab { data } => event_tab_data_json(data),
        CoreSyncEventData::Folder { data } => Object::new()
            .put("id", Json::string(&data.id))
            .put_some("spaceID", some_string(&data.space_id))
            .put_some("parentFolderID", some_string(&data.parent_folder_id))
            .put_some("title", some_string(&data.title))
            .put_some("systemImageName", some_string(&data.system_image_name))
            .put_some("rank", some_double(data.rank))
            .put_some("isExpanded", data.is_expanded.map(Json::Bool))
            .build(),
        CoreSyncEventData::Boost { data } => Object::new()
            .put("id", Json::string(&data.id))
            .put_some("host", some_string(&data.host))
            .put_some("isEnabled", data.is_enabled.map(Json::Bool))
            .put_some("css", some_string(&data.css))
            .put_some("javaScript", some_string(&data.java_script))
            .put_some("zappedSelectors", data.zapped_selectors.as_deref().map(Json::strings))
            .put_some("title", some_string(&data.title))
            .put_some("style", data.style.as_ref().map(boost_style_json))
            .build(),
        CoreSyncEventData::MobileTab { data } => Object::new()
            .put("id", Json::string(&data.id))
            .put_some("urlString", some_string(&data.url_string))
            .put_some("title", some_string(&data.title))
            .put_some("createdAt", some_string(&data.created_at))
            .put_some("lastActivityAt", some_string(&data.last_activity_at))
            .build(),
        CoreSyncEventData::Deleted { id, auto_archive } => Object::new()
            .put("id", Json::string(id))
            .put_some("autoArchive", auto_archive.as_ref().map(auto_archive_json))
            .build(),
        CoreSyncEventData::Unknown => Json::Object(Vec::new()),
    };
    Object::new()
        .put("serverSeq", Json::Int(event.server_seq))
        .put_some("deviceID", some_string(&event.device_id))
        .put("entityType", Json::string(&event.entity_type))
        .put("entityID", Json::string(&event.entity_id))
        .put("op", Json::string(&event.op))
        .put("data", data)
        .put("createdAt", Json::string(&event.created_at))
        .build()
}

// MARK: - Baselines

pub fn outbox_baseline(bytes: &[u8]) -> Decoded<CoreSyncBaseline> {
    let value = json::parse(bytes)?;
    let keys = Keyed::of(&value)?;
    let entities = keys.decode("entities", |value| match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| {
                let keys = Keyed::of(value)?;
                Ok((
                    key.clone(),
                    CoreSyncBaselineEntity {
                        server_seq: keys.decode("serverSeq", integer)?,
                        change: keys.decode("change", change)?,
                    },
                ))
            })
            .collect::<Decoded<HashMap<_, _>>>(),
        _ => error("expected an object"),
    })?;
    Ok(CoreSyncBaseline { entities, deleted_keys: keys.decode("deletedKeys", strings)? })
}

/// Keys in byte order, so the same baseline always has the same bytes.
pub fn outbox_baseline_json(baseline: &CoreSyncBaseline) -> Json {
    let mut keys: Vec<&String> = baseline.entities.keys().collect();
    keys.sort();
    let entities = keys
        .into_iter()
        .map(|key| {
            let entity = &baseline.entities[key];
            (
                key.clone(),
                Object::new()
                    .put("serverSeq", Json::Int(entity.server_seq))
                    .put("change", change_json(&entity.change))
                    .build(),
            )
        })
        .collect();
    let mut deleted: Vec<&String> = baseline.deleted_keys.iter().collect();
    deleted.sort();
    Object::new()
        .put("entities", Json::Object(entities))
        .put("deletedKeys", Json::Array(deleted.into_iter().map(|key| Json::string(key)).collect()))
        .build()
}

fn entries<T>(value: &Value, mut read: impl FnMut(&Value) -> Decoded<T>) -> Decoded<HashMap<String, T>> {
    let keys = Keyed::of(value)?;
    keys.decode("entries", |value| match value {
        Value::Object(map) => map.iter().map(|(id, value)| Ok((id.clone(), read(value)?))).collect(),
        _ => error("expected an object"),
    })
}

fn entries_json<T>(entries: &HashMap<String, T>, mut write: impl FnMut(&T) -> Json) -> Json {
    let mut ids: Vec<&String> = entries.keys().collect();
    ids.sort();
    Object::new()
        .put("entries", Json::Object(ids.into_iter().map(|id| (id.clone(), write(&entries[id]))).collect()))
        .build()
}

pub fn boost_baseline(bytes: &[u8]) -> Decoded<CoreSyncBoostBaseline> {
    let value = json::parse(bytes)?;
    let entries = entries(&value, |value| {
        let keys = Keyed::of(value)?;
        Ok(CoreSyncBoostBaselineEntry {
            server_seq: keys.decode("serverSeq", integer)?,
            record: keys.decode_if_present("record", boost_record)?,
        })
    })?;
    Ok(CoreSyncBoostBaseline { entries })
}

pub fn boost_baseline_json(baseline: &CoreSyncBoostBaseline) -> Json {
    entries_json(&baseline.entries, |entry| {
        Object::new()
            .put("serverSeq", Json::Int(entry.server_seq))
            .put_some("record", entry.record.as_ref().map(boost_record_json))
            .build()
    })
}

pub fn mobile_tab_baseline(bytes: &[u8]) -> Decoded<CoreSyncMobileTabBaseline> {
    let value = json::parse(bytes)?;
    let entries = entries(&value, |value| {
        let keys = Keyed::of(value)?;
        Ok(CoreSyncMobileTabBaselineEntry {
            server_seq: keys.decode("serverSeq", integer)?,
            record: keys.decode_if_present("record", mobile_tab_record)?,
        })
    })?;
    Ok(CoreSyncMobileTabBaseline { entries })
}

pub fn mobile_tab_baseline_json(baseline: &CoreSyncMobileTabBaseline) -> Json {
    entries_json(&baseline.entries, |entry| {
        Object::new()
            .put("serverSeq", Json::Int(entry.server_seq))
            .put_some("record", entry.record.as_ref().map(mobile_tab_record_json))
            .build()
    })
}

// MARK: - Session records

pub fn tab_snapshot(value: &Value) -> Decoded<CoreTabSnapshot> {
    let keys = Keyed::of(value)?;
    let id = keys.decode_if_present("id", string)?;
    let url_string = keys.decode("urlString", string)?;
    let pinned_url_string = keys.decode_if_present("pinnedURLString", string)?;
    let user_title_override = keys.decode_if_present("userTitleOverride", string)?;
    let placement = match keys.decode_if_present("placement", placement)? {
        Some(placement) => placement,
        None if keys.decode_if_present("isPinned", boolean)?.unwrap_or(false) => CoreTabPlacement::SpacePinned,
        None => CoreTabPlacement::Temporary,
    };
    Ok(CoreTabSnapshot {
        id,
        url_string,
        pinned_url_string,
        user_title_override,
        placement,
        space_id: keys.decode_if_present("spaceID", string)?,
        pinned_folder_id: keys.decode_if_present("pinnedFolderID", string)?,
        pinned_sibling_rank: keys.decode_if_present("pinnedSiblingRank", double)?,
        last_activity_timestamp: keys.decode_if_present("lastActivityTimestamp", double)?,
        page_title: keys.decode_if_present("pageTitle", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
    })
}

pub fn tab_snapshot_json(tab: &CoreTabSnapshot) -> Json {
    Object::new()
        .put_some("id", some_string(&tab.id))
        .put("urlString", Json::string(&tab.url_string))
        .put_some("pinnedURLString", some_string(&tab.pinned_url_string))
        .put_some("userTitleOverride", some_string(&tab.user_title_override))
        .put("placement", placement_json(tab.placement))
        .put_some("spaceID", some_string(&tab.space_id))
        .put_some("pinnedFolderID", some_string(&tab.pinned_folder_id))
        .put_some("pinnedSiblingRank", some_double(tab.pinned_sibling_rank))
        .put_some("lastActivityTimestamp", some_double(tab.last_activity_timestamp))
        .put_some("pageTitle", some_string(&tab.page_title))
        .put_some("systemImageName", some_string(&tab.system_image_name))
        .build()
}

/// A whole session as the Mac app's Export Data writes it (`BrowserTabSessionSnapshot`): its version, Spaces,
/// folders, tabs, their addresses again as `tabURLStrings`, and its Split Views. Write it with
/// [`Json::write_pretty`] and [`json::Format::SORTED`].
pub fn session_recovery_json(snapshot: &CoreSessionSnapshot) -> Json {
    let space = space_snapshot_json;
    let folder = folder_snapshot_json;
    let urls: Vec<String> = snapshot.tabs.iter().map(|tab| tab.url_string.clone()).collect();
    Object::new()
        .put("version", Json::Int(crate::profile_document::current_version()))
        .put_some("spaces", snapshot.spaces.as_ref().map(|spaces| Json::Array(spaces.iter().map(space).collect())))
        .put_some(
            "pinnedTabFolders",
            snapshot.pinned_tab_folders.as_ref().map(|folders| Json::Array(folders.iter().map(folder).collect())),
        )
        .put("tabs", Json::Array(snapshot.tabs.iter().map(tab_snapshot_json).collect()))
        .put("tabURLStrings", Json::strings(&urls))
        .put_some(
            "splitGroups",
            snapshot.split_groups.as_ref().map(|groups| Json::Array(groups.iter().map(split_group_json).collect())),
        )
        .build()
}

pub fn space_snapshot_json(space: &CoreSpaceSnapshot) -> Json {
    Object::new()
        .put("id", Json::string(&space.id))
        .put("title", Json::string(&space.title))
        .put("systemImageName", Json::string(&space.system_image_name))
        .put("isPinnedSectionCollapsed", Json::Bool(space.is_pinned_section_collapsed))
        .put_some("selectedTabIndex", space.selected_tab_index.map(Json::Int))
        .put_some("colorName", some_string(&space.color_name))
        .put_some("profileDirectory", some_string(&space.profile_directory))
        .build()
}

pub fn space_snapshot(value: &Value) -> Decoded<CoreSpaceSnapshot> {
    let keys = Keyed::of(value)?;
    Ok(CoreSpaceSnapshot {
        id: keys.decode("id", string)?,
        title: keys.decode("title", string)?,
        system_image_name: keys.decode("systemImageName", string)?,
        is_pinned_section_collapsed: keys.decode_if_present("isPinnedSectionCollapsed", boolean)?.unwrap_or(false),
        selected_tab_index: keys.decode_if_present("selectedTabIndex", integer)?,
        color_name: keys.decode_if_present("colorName", string)?,
        profile_directory: keys.decode_if_present("profileDirectory", string)?,
    })
}

pub fn folder_snapshot_json(folder: &CoreFolderSnapshot) -> Json {
    Object::new()
        .put("id", Json::string(&folder.id))
        .put("spaceID", Json::string(&folder.space_id))
        .put_some("parentFolderID", some_string(&folder.parent_folder_id))
        .put("title", Json::string(&folder.title))
        .put_some("systemImageName", some_string(&folder.system_image_name))
        .put("isExpanded", Json::Bool(folder.is_expanded))
        .put_some("pinnedSiblingRank", some_double(folder.pinned_sibling_rank))
        .build()
}

pub fn folder_snapshot(value: &Value) -> Decoded<CoreFolderSnapshot> {
    let keys = Keyed::of(value)?;
    Ok(CoreFolderSnapshot {
        id: keys.decode("id", string)?,
        space_id: keys.decode("spaceID", string)?,
        parent_folder_id: keys.decode_if_present("parentFolderID", string)?,
        title: keys.decode("title", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
        is_expanded: keys.decode_if_present("isExpanded", boolean)?.unwrap_or(true),
        pinned_sibling_rank: keys.decode_if_present("pinnedSiblingRank", double)?,
    })
}

fn archive_close_kind(value: &Value) -> Decoded<CoreTabArchiveCloseKind> {
    Ok(match strict_raw(value, &["manual", "automatic", "deletedContainer"])? {
        "automatic" => CoreTabArchiveCloseKind::Automatic,
        "deletedContainer" => CoreTabArchiveCloseKind::DeletedContainer,
        _ => CoreTabArchiveCloseKind::Manual,
    })
}

fn archive_close_kind_json(kind: CoreTabArchiveCloseKind) -> Json {
    Json::string(match kind {
        CoreTabArchiveCloseKind::Manual => "manual",
        CoreTabArchiveCloseKind::Automatic => "automatic",
        CoreTabArchiveCloseKind::DeletedContainer => "deletedContainer",
    })
}

fn archive_group(value: &Value) -> Decoded<CoreTabArchiveGroup> {
    let keys = Keyed::of(value)?;
    Ok(CoreTabArchiveGroup {
        kind: match strict_raw(keys.value("kind")?, &["space", "folder"])? {
            "space" => CoreTabArchiveGroupKind::Space,
            _ => CoreTabArchiveGroupKind::Folder,
        },
        title: keys.decode("title", string)?,
        system_image_name: keys.decode_if_present("systemImageName", string)?,
        space: keys.decode_if_present("space", space_snapshot)?,
        space_index: keys.decode_if_present("spaceIndex", integer)?.and_then(|index| u32::try_from(index).ok()),
        folders: keys.decode("folders", |value| array(value, folder_snapshot))?,
        tabs: keys.decode("tabs", |value| array(value, tab_snapshot))?,
        // Keep the recorded fractions byte-stable for the receipt and an in-memory Undo.
        split_groups: keys.decode_if_present("splitGroups", |value| array(value, split_group_fields))?,
    })
}

fn archive_group_json(group: &CoreTabArchiveGroup) -> Json {
    Object::new()
        .put(
            "kind",
            Json::string(match group.kind {
                CoreTabArchiveGroupKind::Space => "space",
                CoreTabArchiveGroupKind::Folder => "folder",
            }),
        )
        .put("title", Json::string(&group.title))
        .put_some("systemImageName", some_string(&group.system_image_name))
        .put_some("space", group.space.as_ref().map(space_snapshot_json))
        .put_some("spaceIndex", group.space_index.map(|index| Json::Int(i64::from(index))))
        .put("folders", Json::Array(group.folders.iter().map(folder_snapshot_json).collect()))
        .put("tabs", Json::Array(group.tabs.iter().map(tab_snapshot_json).collect()))
        .put_some(
            "splitGroups",
            group.split_groups.as_ref().map(|groups| Json::Array(groups.iter().map(split_group_json).collect())),
        )
        .build()
}

pub fn archive_entry_value(value: &Value) -> Decoded<CoreTabArchiveEntry> {
    let keys = Keyed::of(value)?;
    Ok(CoreTabArchiveEntry {
        id: keys.decode("id", string)?,
        tab: keys.decode("tab", tab_snapshot)?,
        archived_at: keys.decode("archivedAt", double)?,
        title: keys.decode_if_present("title", string)?,
        closed_by: keys.lenient("closedBy", archive_close_kind),
        group: keys.decode_if_present("group", archive_group)?,
    })
}

/// Entries without a close kind or group write neither key, so their digests stay those of earlier versions.
pub fn archive_entry(entry: &CoreTabArchiveEntry) -> Json {
    Object::new()
        .put("id", Json::string(&entry.id))
        .put("tab", tab_snapshot_json(&entry.tab))
        .put("archivedAt", Json::Double(entry.archived_at))
        .put_some("title", some_string(&entry.title))
        .put_some("closedBy", entry.closed_by.map(archive_close_kind_json))
        .put_some("group", entry.group.as_ref().map(archive_group_json))
        .build()
}

/// A malformed orientation, fraction or label drops alone; the id and members must be there.
pub fn split_group(value: &Value) -> Decoded<CoreTabSplitGroup> {
    split_group_fields(value).map(archive::normalized_group)
}

fn split_group_fields(value: &Value) -> Decoded<CoreTabSplitGroup> {
    let keys = Keyed::of(value)?;
    let tab_ids = keys.decode("tabIDs", strings)?;
    let id = keys.decode("id", string)?;
    let orientation = match keys.lenient("orientation", string).as_deref() {
        Some("vertical") => CoreTabSplitOrientation::Vertical,
        _ => CoreTabSplitOrientation::Horizontal,
    };
    Ok(CoreTabSplitGroup {
        id,
        tab_ids,
        orientation,
        fractions: keys.lenient("fractions", |value| array(value, double)),
        focused_tab_id: keys.lenient("focusedTabID", string),
        title: keys.lenient("title", string),
        system_image_name: keys.lenient("systemImageName", string),
    })
}

pub fn split_group_json(group: &CoreTabSplitGroup) -> Json {
    Object::new()
        .put("id", Json::string(&group.id))
        .put("tabIDs", Json::strings(&group.tab_ids))
        .put(
            "orientation",
            Json::string(match group.orientation {
                CoreTabSplitOrientation::Horizontal => "horizontal",
                CoreTabSplitOrientation::Vertical => "vertical",
            }),
        )
        .put_some(
            "fractions",
            group.fractions.as_ref().map(|fractions| Json::Array(fractions.iter().map(|f| Json::Double(*f)).collect())),
        )
        .put_some("focusedTabID", some_string(&group.focused_tab_id))
        .put_some("title", some_string(&group.title))
        .put_some("systemImageName", some_string(&group.system_image_name))
        .build()
}

// MARK: - Wire

/// What the server answers to a pull.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncPullResponse {
    pub protocol_version: Option<i64>,
    pub supported_push_versions: Option<Vec<i64>>,
    /// What the server carries beyond its versions, such as `folderState`; `None` from a server that lists none.
    pub capabilities: Option<Vec<String>>,
    pub cursor: i64,
    pub events: Vec<CoreSyncEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncOutcomeStatus {
    Applied,
    Deleted,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSyncOutcome {
    pub operation_index: i64,
    pub status: CoreSyncOutcomeStatus,
    pub reason: Option<String>,
}

/// What the server answers to a push. Version 2 receipts have no outcomes, and may lack their version
/// and mutation.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSyncPushResponse {
    pub protocol_version: Option<i64>,
    pub mutation_id: Option<String>,
    pub cursor: i64,
    pub events: Vec<CoreSyncEvent>,
    pub outcomes: Vec<CoreSyncOutcome>,
}

pub fn pull_request_json(device_id: &str, cursor: i64, limit: i64, protocol_version: Option<i64>) -> Json {
    Object::new()
        .put("deviceID", Json::string(device_id))
        .put("cursor", Json::Int(cursor))
        .put("limit", Json::Int(limit))
        .put_some("protocolVersion", protocol_version.map(Json::Int))
        .build()
}

pub fn pull_response(bytes: &[u8]) -> Decoded<CoreSyncPullResponse> {
    let value = json::parse(bytes)?;
    let keys = Keyed::of(&value)?;
    Ok(CoreSyncPullResponse {
        protocol_version: keys.decode_if_present("protocolVersion", integer)?,
        supported_push_versions: keys.decode_if_present("supportedPushVersions", |value| array(value, integer))?,
        capabilities: keys.decode_if_present("capabilities", |value| array(value, string))?,
        cursor: keys.decode("cursor", integer)?,
        events: keys.decode("events", |value| array(value, event))?,
    })
}

/// The push body of a queued row: its version, identity, this device and its changes or operations.
pub fn push_request_json(mutation: &CoreQueuedMutation, device_id: &str) -> Json {
    let Json::Object(members) = queued_mutation_json(mutation) else { unreachable!("a row is an object") };
    let items = members.into_iter().find(|(key, _)| key != "id").expect("items");
    Object::new()
        .put("protocolVersion", Json::Int(mutation.protocol_version()))
        .put("mutationID", Json::string(mutation.id()))
        .put("deviceID", Json::string(device_id))
        .put(&items.0, items.1)
        .build()
}

const EXPIRY_REASONS: &[&str] =
    &["missing", "state_changed", "not_temporary", "activity_unknown", "not_expired", "response_limit"];

fn outcome(version: i64) -> impl Fn(&Value) -> Decoded<CoreSyncOutcome> {
    move |value| {
        let keys = Keyed::of(value)?;
        let status = match keys.decode("status", |value| strict_raw(value, &["applied", "deleted", "rejected"]))? {
            "applied" => CoreSyncOutcomeStatus::Applied,
            "deleted" => CoreSyncOutcomeStatus::Deleted,
            _ => CoreSyncOutcomeStatus::Rejected,
        };
        let reason = if version == 5 {
            keys.decode_if_present("reason", |value| strict_raw(value, EXPIRY_REASONS).map(str::to_owned))?
        } else {
            keys.decode_if_present("reason", string)?
        };
        Ok(CoreSyncOutcome { operation_index: keys.decode("operationIndex", integer)?, status, reason })
    }
}

pub fn push_response(version: i64, bytes: &[u8]) -> Decoded<CoreSyncPushResponse> {
    let value = json::parse(bytes)?;
    let keys = Keyed::of(&value)?;
    if version == 2 {
        return Ok(CoreSyncPushResponse {
            protocol_version: keys.decode_if_present("protocolVersion", integer)?,
            mutation_id: keys.decode_if_present("mutationID", string)?,
            cursor: keys.decode("cursor", integer)?,
            events: keys.decode("events", |value| array(value, event))?,
            outcomes: Vec::new(),
        });
    }
    Ok(CoreSyncPushResponse {
        protocol_version: Some(keys.decode("protocolVersion", integer)?),
        mutation_id: Some(keys.decode("mutationID", string)?),
        cursor: keys.decode("cursor", integer)?,
        events: keys.decode("events", |value| array(value, event))?,
        outcomes: keys.decode("outcomes", |value| array(value, outcome(version)))?,
    })
}

/// The `message` of a server error, if the body has one.
pub fn error_message(bytes: &[u8]) -> Option<String> {
    let value = json::parse(bytes).ok()?;
    Keyed::of(&value).ok()?.decode("message", string).ok()
}
