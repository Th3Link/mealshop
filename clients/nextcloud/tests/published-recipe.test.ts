import { describe, expect, it } from 'vitest'
import { publishedToText } from '../src/published-recipe'
import type { PublishedRecipe } from '../src/interdata-api'

const item = (content: PublishedRecipe['content'], lines: unknown[] = []) =>
  ({ id: 'rec-1', revision: 1, content, checks: { findings: [], lines } }) as PublishedRecipe

describe('publishedToText', () => {
  it('keeps exact amounts with known units and the id the service matched', () => {
    const text = publishedToText(
      item(
        {
          title: 'Linsensuppe',
          servings: 4,
          ingredients: [
            { text: '250 g rote Linsen', amount: '250', unit: 'g', ingredient_id: 'red-lentils' },
            { text: '2 EL Öl', amount: '2', unit: 'EL' },
          ],
          steps: [{ text: 'Kochen.' }],
        },
        [{ line: 1, ingredient: { status: 'matched', id: 'red-lentils' } }],
      ),
    )
    expect(text).toMatchObject({ title: 'Linsensuppe', servings: 4, steps: ['Kochen.'] })
    expect(text.ingredients[0]).toMatchObject({
      raw: '250 g rote Linsen',
      amount: '250',
      unit: 'g',
      ingredient_id: 'red-lentils',
      name: 'rote Linsen',
    })
    expect(text.ingredients[1]).toMatchObject({ amount: '2', unit: 'tbsp', name: 'Öl' })
    expect(text.ingredients[1]).not.toHaveProperty('ingredient_id')
  })
  it('never trusts an id the check did not match and never guesses an amount', () => {
    const text = publishedToText(
      item(
        {
          title: 'x',
          ingredients: [
            { text: '1 Prise Salz', ingredient_id: 'salt' },
            { text: '1/2 cup Milch', amount: '0.5', unit: 'cup' },
            { text: '3 kg Mehl', amount: '3,5', unit: 'kg' },
          ],
        },
        [{ line: 1, ingredient: { status: 'unmatched', id: null } }],
      ),
    )
    for (const line of text.ingredients) {
      expect(line).not.toHaveProperty('ingredient_id')
      expect(line.amount).toBeNull()
      expect(line.unit).toBeNull()
    }
    expect(text.servings).toBeNull()
  })
})
