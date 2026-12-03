//! C lowering of `@schema(T, A, ..)`: static `vx_SchemaType` / `vx_SchemaField` / `vx_SchemaVariant`
//! arrays per table (layout from `sizeof` / `alignof` / `offsetof`), one static value per attribute use,
//! and a `const void*` array the `attrs` slices point into.

use super::*;
use crate::binder::{SchemaFieldPath, SchemaTable};

impl Emitter<'_> {
    /// The `(element type, name, length, rows)` arrays of schema table `idx`, in dependency order.
    pub(super) fn schema_tables(&mut self, idx: usize) -> Vec<(String, String, usize, String)> {
        let table: SchemaTable = self.sema.schemas[idx].clone();
        let Some([_, st, sf, sv]) = self.sema.schema_decls else { return Vec::new() };
        let n_attrs = table.attrs.len();
        let mut out = Vec::new();
        // Attribute values, then the pointer slots (types first, then fields; `n_attrs` slots each).
        let mut slots: Vec<String> = Vec::new();
        let rows_attrs = table.types.iter().map(|t| &t.attrs).chain(table.fields.iter().map(|f| &f.attrs)).cloned().collect::<Vec<_>>();
        for uses in &rows_attrs {
            for b in uses {
                match b {
                    Some(b) => {
                        let name = format!("vx_schema_{idx}_a{}", slots.len());
                        let ac = self.sema.structs[&b.attr].c_name.clone();
                        let init = self.attr_init(b);
                        out.push((ac, name.clone(), 1, format!("    {init},")));
                        slots.push(format!("    &{name}[0],"));
                    }
                    None => slots.push("    nullptr,".into()),
                }
            }
        }
        let slot_name = format!("vx_schema_{idx}_p");
        let has_slots = n_attrs > 0 && !slots.is_empty();
        if has_slots {
            out.push(("void*".into(), slot_name.clone(), slots.len(), slots.join("\n")));
        }
        let attrs_init = |slot: usize| -> String {
            if has_slots { format!("{{ .ptr = &{slot_name}[{}], .len = {n_attrs} }}", slot * n_attrs) } else { "{ .ptr = nullptr, .len = 0 }".into() }
        };
        let mut type_rows = Vec::new();
        for (i, r) in table.types.iter().enumerate() {
            let (size, align) = if matches!(self.sema.types.get(r.ty), Type::Error | Type::Void | Type::Null | Type::CUnknown) {
                ("0".to_string(), "1".to_string())
            } else {
                let c = self.c_type(r.ty);
                (format!("sizeof({c})"), format!("alignof({c})"))
            };
            type_rows.push(format!(
                "    {{ .kind = {}, .pod = {}, .mutable = {}, .size = {size}, .align = {align}, .elem = {}, .len = {}, .first = {}, .count = {}, .name = {}, .attrs = {} }},",
                r.kind,
                r.pod,
                r.mutable,
                r.elem,
                r.len,
                r.first,
                r.count,
                Self::const_str(&r.name),
                attrs_init(i)
            ));
        }
        out.push((self.sema.structs[&st].c_name.clone(), format!("vx_schema_{idx}_t"), type_rows.len(), type_rows.join("\n")));
        if !table.fields.is_empty() {
            let mut rows = Vec::new();
            for (i, f) in table.fields.iter().enumerate() {
                let container = self.c_type(f.container);
                let member = match &f.path {
                    SchemaFieldPath::Struct(n) => local_name(n),
                    SchemaFieldPath::Variant(v, n) => format!("data.{}.{}", local_name(v), local_name(n)),
                };
                rows.push(format!(
                    "    {{ .name = {}, .type = {}, .offset = offsetof({container}, {member}), .attrs = {} }},",
                    Self::const_str(&f.name),
                    f.ty,
                    attrs_init(table.types.len() + i)
                ));
            }
            out.push((self.sema.structs[&sf].c_name.clone(), format!("vx_schema_{idx}_f"), rows.len(), rows.join("\n")));
        }
        if !table.variants.is_empty() {
            let rows: Vec<String> = table
                .variants
                .iter()
                .map(|v| format!("    {{ .name = {}, .discr = {}, .first = {}, .count = {} }},", Self::const_str(&v.name), c_i64(v.discr), v.first, v.count))
                .collect();
            out.push((self.sema.structs[&sv].c_name.clone(), format!("vx_schema_{idx}_v"), rows.len(), rows.join("\n")));
        }
        out
    }

    /// The `Schema` value of table `idx`: slices over its static arrays.
    pub(super) fn schema_value(&mut self, idx: usize, t: TypeId) -> String {
        let table = &self.sema.schemas[idx];
        let slice = |name: String, n: usize| if n == 0 { "{ .ptr = nullptr, .len = 0 }".to_string() } else { format!("{{ .ptr = {name}, .len = {n} }}") };
        let body = format!(
            "{{ .types = {}, .fields = {}, .variants = {} }}",
            slice(format!("vx_schema_{idx}_t"), table.types.len()),
            slice(format!("vx_schema_{idx}_f"), table.fields.len()),
            slice(format!("vx_schema_{idx}_v"), table.variants.len())
        );
        if self.const_ctx { body } else { format!("({}){body}", self.c_type(t)) }
    }
}

/// An `int64_t` literal that is valid C for every value (including `INT64_MIN`).
fn c_i64(v: i64) -> String {
    if v == i64::MIN { "INT64_MIN".into() } else { format!("INT64_C({v})") }
}
