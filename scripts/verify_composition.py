#!/usr/bin/env python3
"""Check the composition identity file against the catalogue and the allergen classifications."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ORIGINS = {"plant", "fungus", "other_non_animal", "milk", "egg", "poultry", "beef", "fish"}
LACTOSE = {"none", "contains", "free", "unknown"}
SLAUGHTER = {"none", "contains", "unknown"}
MEAT = {"poultry", "beef", "fish"}
# Positive allergen identity and what it implies here.
ALLERGEN_ORIGIN = {"milk": "milk", "egg": "egg", "fish": "fish"}


def load(name):
    return json.loads((ROOT / "data" / name).read_text(encoding="utf-8"))


def main():
    catalogue = load("catalogue.json")
    composition = load("composition.json")
    allergens = load("allergens.json")
    records = {i["id"]: i["source"]["record_id"] for i in catalogue["ingredients"]}
    errors = []
    if composition["catalogue_version"] != catalogue["version"]:
        errors.append("catalogue_version differs from data/catalogue.json; review new ingredients")
    for field in ("origin", "lactose", "slaughter_products"):
        expected = {"origin": ORIGINS, "lactose": LACTOSE, "slaughter_products": SLAUGHTER}[field]
        if set(composition["fields"][field]) != expected:
            errors.append(f"fields.{field} does not describe exactly {sorted(expected)}")
    seen = {}
    for entry in composition["entries"] + composition["unclassified"]:
        id_ = entry.get("ingredient_id")
        if id_ in seen:
            errors.append(f"{id_}: listed twice")
        seen[id_] = entry
        if id_ not in records:
            errors.append(f"{id_}: not in the catalogue")
        elif entry.get("source_record_id") != records[id_]:
            errors.append(f"{id_}: source_record_id differs from the catalogue")
    for id_ in records:
        if id_ not in seen:
            errors.append(f"{id_}: neither classified nor listed as unclassified")
    for entry in composition["unclassified"]:
        if set(entry) != {"ingredient_id", "source_record_id", "reason"} or not entry["reason"]:
            errors.append(f"{entry.get('ingredient_id')}: an unclassified entry needs exactly a reason")
    for entry in composition["entries"]:
        id_ = entry["ingredient_id"]
        if set(entry) != {"ingredient_id", "source_record_id", "origin", "gluten_cereal",
                          "lactose", "slaughter_products"}:
            errors.append(f"{id_}: unexpected or missing fields")
            continue
        origin = entry["origin"]
        if origin not in ORIGINS or entry["lactose"] not in LACTOSE \
                or entry["slaughter_products"] not in SLAUGHTER \
                or not isinstance(entry["gluten_cereal"], bool):
            errors.append(f"{id_}: value outside the documented fields")
        if (origin == "milk") == (entry["lactose"] == "none"):
            errors.append(f"{id_}: lactose is \"none\" exactly for what is not a milk product")
        if (origin in MEAT) != (entry["slaughter_products"] == "contains"):
            errors.append(f"{id_}: slaughter_products is \"contains\" exactly for meat and fish")
        if entry["slaughter_products"] == "unknown" and origin != "milk":
            errors.append(f"{id_}: only milk products may have unknown slaughter products")
        if entry["gluten_cereal"] and origin != "plant":
            errors.append(f"{id_}: a gluten cereal is a plant")
    # A positive allergen identity must not be contradicted by a classification.
    classified = {e["ingredient_id"]: e for e in composition["entries"]}
    for allergen in allergens["entries"]:
        entry = classified.get(allergen["ingredient_id"])
        if entry is None:
            continue
        kind = allergen["allergen_id"]
        if kind == "gluten_cereals" and not entry["gluten_cereal"]:
            errors.append(f"{entry['ingredient_id']}: allergens.json names a gluten cereal")
        if kind in ALLERGEN_ORIGIN and entry["origin"] != ALLERGEN_ORIGIN[kind]:
            errors.append(f"{entry['ingredient_id']}: allergens.json names {kind}")
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"composition: {len(classified)} classified, {len(composition['unclassified'])} unclassified")


if __name__ == "__main__":
    main()
