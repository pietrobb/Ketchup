use serde_json::{Value, json};

/// How the picture of `export presentation_png` looks.
pub(super) fn image() -> Value {
    json!({"type": "object", "additionalProperties": false, "description": "For export presentation_png: how the picture looks; what is left out is as File > Export > Presentation image shows first (1920 × 1080, white, soft shadows, shading in corners and outlines on, every part opaque, no dimensions or labels). The modelling view is not changed.", "properties": {
        "width": {"type": "integer", "minimum": 1, "maximum": 8192, "description": "Pixels; width × height is at most 24000000 (invalid_params names the limit). A large image has its edges smoothed less to fit."}, "height": {"type": "integer", "minimum": 1, "maximum": 8192},
        "background": {"type": "string", "description": "white, transparent (PNG alpha; the model and its ground shadow stay) or a colour #rrggbb."},
        "shadows": {"type": "boolean", "description": "Soft sun shadows on the parts and on the ground under the model."},
        "ambient_occlusion": {"type": "boolean", "description": "Shading in corners."},
        "outlines": {"type": "boolean", "description": "Outlines at the model's edges."},
        "dimensions": {"type": "boolean", "description": "The model's overall width, depth and height as dimension lines beside it, in mm (default false)."},
        "part_labels": {"type": "boolean", "description": "Name each component once, by a label on top of its first visible part (default false)."},
        "labels": {"type": "array", "maxItems": 200, "description": "Texts joined by a leader line to points of the model, e.g. [{\"text\": \"PVC membrane 0.8 mm\", \"at_mm\": [0, 0, 2400]}]; drawn with part_labels' labels, at most 200 together.", "items": {"type": "object", "additionalProperties": false, "required": ["text", "at_mm"], "properties": {
            "text": {"type": "string", "minLength": 1, "maxLength": 120, "description": "One line."},
            "at_mm": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "The point x, y, z in model millimetres, on or near the model: one farther from it than the model is large refuses the export."}
        }}},
        "opacity_percent": {"type": "object", "additionalProperties": {"type": "integer", "minimum": 0, "maximum": 100}, "description": "Material name (as the bill of materials lists it) to percent opaque, e.g. {\"PVC membrane\": 35}; parts of other materials are opaque. A material no visible part is of refuses the export with export_refused."},
    }})
}
