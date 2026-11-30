import type { TextRecipe } from './recipe-text'
import type { Unit } from './quantity-api'
import type { PublishedRecipe } from './interdata-api'

const units: Record<string, Unit> = {
  g: 'g',
  kg: 'kg',
  ml: 'ml',
  l: 'l',
  tsp: 'tsp',
  tbsp: 'tbsp',
  piece: 'piece',
  tl: 'tsp',
  el: 'tbsp',
  stück: 'piece',
  stueck: 'piece',
}
const decimal = /^\d{1,12}(\.\d{1,6})?$/

/** A published recipe as the starting point of the usual review. The amount is kept only when it
 * is an exact decimal with a unit this app knows; otherwise the written line stays as it was.
 * An ingredient counts as identified only where the recipe service's own check matched it. */
export function publishedToText(item: PublishedRecipe): TextRecipe {
  const matched = new Map<number, string>()
  for (const line of item.checks?.lines ?? [])
    if (line.ingredient.status === 'matched' && line.ingredient.id)
      matched.set(line.line, line.ingredient.id)
  return {
    title: (item.content.title ?? '').slice(0, 200),
    servings: item.content.servings ?? null,
    ingredients: (item.content.ingredients ?? []).map((line, index) => {
      const raw = line.text ?? [line.amount, line.unit].filter(Boolean).join(' ')
      const unit = line.unit ? (units[line.unit.toLowerCase()] ?? null) : null
      const exact = line.amount !== undefined && decimal.test(line.amount) && unit !== null
      const id = matched.get(index + 1)
      return {
        raw,
        amount: exact ? (line.amount ?? null) : null,
        unit: exact ? unit : null,
        name: raw.replace(/^[\d.,/\s]+\p{L}*\.?\s+/u, '').trim() || raw,
        ...(id ? { ingredient_id: id } : {}),
      }
    }),
    steps: (item.content.steps ?? []).map((step) => step.text),
  }
}
