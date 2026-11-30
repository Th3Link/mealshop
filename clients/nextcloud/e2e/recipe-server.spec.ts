import { test, expect } from '@playwright/test'
import AxeBuilder from '@axe-core/playwright'
import { recordFixture } from './fixtures'

// Needs a local recipe service the Mealshop server points to (MEALSHOP_INTERDATA_URL) and its
// two throwaway tokens in the environment. Never run against the public service.
const upload = process.env.MEALSHOP_TEST_INTERDATA_UPLOAD ?? ''
const moderator = process.env.MEALSHOP_TEST_INTERDATA_MODERATOR ?? ''
const axe = async (page: import('@playwright/test').Page) =>
  (
    await new AxeBuilder({ page })
      .include('.mealshop')
      .withTags(['wcag2a', 'wcag2aa', 'wcag21aa', 'wcag22aa'])
      .analyze()
  ).violations

test('a recipe is shared after a preview, reviewed by the owner and published', async ({
  page,
}) => {
  test.skip(!upload || !moderator, 'no local recipe service configured')
  test.setTimeout(180000)
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  await page.goto('/index.php/apps/app_api/embedded/mealshop/main/households')
  await page.locator('#user').fill(process.env.MEALSHOP_TEST_USER ?? '')
  await page.locator('#password').fill(process.env.MEALSHOP_TEST_PASSWORD ?? '')
  await page.getByRole('button', { name: 'Log in', exact: true }).click()
  await page
    .getByLabel('Household name', { exact: true })
    .fill(`Browser verification ${Date.now()}`)
  await page.getByRole('button', { name: 'Create household', exact: true }).click()
  await recordFixture(page, 'recipe-server.spec.ts')

  const title = `Synthetic shared porridge ${Date.now()}`
  await page.getByRole('link', { name: 'Add recipe', exact: true }).click()
  await page.getByRole('button', { name: /^Paste or dictate/ }).click()
  await page
    .getByLabel('Recipe text', { exact: true })
    .fill(
      [title, 'for 2 people', '', 'Ingredients', '120 g Oats', '', 'Method', '1. Cook.'].join('\n'),
    )
  await page.getByRole('button', { name: 'Review recipe', exact: true }).click()
  await page.getByRole('button', { name: 'Save changes', exact: true }).click()
  await expect(page.getByRole('heading', { name: title, exact: true })).toBeVisible()

  // Without a token the page explains what is missing and offers no upload.
  await page.getByRole('link', { name: 'Share on recipe server', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Recipe server', exact: true })).toBeVisible()
  const card = page.locator('.rs-card').first()
  await expect(card).toContainText(title)
  await expect(card).toContainText('120 g Oats')
  await expect(page.getByText(/^Uploading is not set up yet/)).toBeVisible()
  await expect(page.getByRole('button', { name: 'Upload for review', exact: true })).toHaveCount(0)
  expect(await axe(page)).toEqual([])

  // The owner stores both tokens; they are not shown again.
  await page.getByLabel('Upload token (not stored)', { exact: true }).fill(upload)
  await page.getByLabel('Moderator token (not stored)', { exact: true }).fill(moderator)
  await page.getByRole('button', { name: 'Save tokens', exact: true }).click()
  await expect(page.getByText('Tokens saved.', { exact: true })).toBeVisible()
  await expect(page.getByLabel('Upload token (stored)', { exact: true })).toHaveValue('')
  expect(await page.content()).not.toContain(upload)

  // Upload needs the explicit dedication.
  await page.reload()
  const send = page.getByRole('button', { name: 'Upload for review', exact: true })
  await expect(send).toBeDisabled()
  await page.getByText(/^This is my own recipe, written in my own words\./).click()
  await send.click()
  await expect(page.getByText('Uploaded. A moderator now reviews the recipe.')).toBeVisible()
  const row = page.locator('.rs-list > li').filter({ hasText: title }).first()
  await expect(row).toContainText('Waiting for review')
  await row.getByRole('button', { name: 'Show check result', exact: true }).click()
  await expect(row.locator('.rs-card')).toBeVisible()

  // Moderation: the upload waits in the queue; accepting publishes it.
  const queued = page
    .locator(
      '#rs-moderation ~ .rs-list > li, section[aria-labelledby="rs-moderation"] .rs-list > li',
    )
    .filter({ hasText: title })
    .first()
  await queued.getByRole('button', { name: 'Review', exact: true }).click()
  const review = page.locator('.rs-case')
  await expect(review).toContainText('120 g Oats')
  await expect(review).toContainText('recognised (oats)')
  expect(await axe(page)).toEqual([])
  await expect(review.getByRole('button', { name: 'Reject', exact: true })).toBeDisabled()
  await review.getByLabel('Your name as reviewer', { exact: true }).fill('Synthetic reviewer')
  await review.getByRole('button', { name: 'Accept and publish', exact: true }).click()
  await expect(page.getByText('Decision saved.', { exact: true })).toBeVisible()
  await expect(review).toContainText(/Public id: rec-/)
  await expect(row).toContainText('Published')

  // Another cook finds the published recipe, looks at it and reviews a copy before saving.
  await page.getByRole('link', { name: 'Recipes', exact: true }).click()
  await page.getByRole('link', { name: 'Add recipe', exact: true }).first().click()
  await page.getByRole('button', { name: /^Choose from the recipe server/ }).click()
  await page.getByLabel('Words in the title', { exact: true }).fill(title)
  await page.getByRole('button', { name: 'Search', exact: true }).click()
  await page.getByRole('button', { name: `Look at: ${title}`, exact: true }).click()
  const published = page.locator('.published-recipes .rs-card')
  await expect(published).toContainText('120 g Oats')
  await expect(published).toContainText('Public domain (CC0 1.0)')
  expect(await axe(page)).toEqual([])
  await page.getByRole('button', { name: 'Use as a new recipe', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Review and save', exact: true })).toBeVisible()
  await expect(page.getByLabel('Recipe title', { exact: true })).toHaveValue(title)
  await page.getByRole('button', { name: 'Save changes', exact: true }).click()
  await expect(page.getByRole('heading', { name: title, exact: true })).toBeVisible()
  await expect(page.getByText(/120\s+g\s+· Oats/)).toBeVisible()

  // Back to moderation for the withdrawal.
  await page.getByRole('link', { name: 'Recipe server', exact: true }).click()
  await row.getByRole('button', { name: 'Open in moderation', exact: true }).click()

  // A published recipe can only be withdrawn, with a reason.
  const takeBack = review.getByRole('button', { name: 'Withdraw from publication', exact: true })
  await expect(takeBack).toBeDisabled()
  await review.getByLabel('Reason', { exact: true }).fill('Synthetic withdrawal')
  await takeBack.click()
  await expect(page.getByText('Withdrawn.', { exact: true })).toBeVisible()
  await expect(row).toContainText('Withdrawn')

  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 })
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true)
  }
  await page.locator('#mealshop-language').selectOption('de')
  await expect(page.getByRole('heading', { name: 'Rezept-Server', exact: true })).toBeVisible()
  expect(errors).toEqual([])
})
