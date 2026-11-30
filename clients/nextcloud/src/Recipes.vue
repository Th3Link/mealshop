<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, toRaw, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { z } from 'zod'
import NcButton from '@nextcloud/vue/components/NcButton'
import NcTextField from './LabeledField.vue'
import NcNoteCard from '@nextcloud/vue/components/NcNoteCard'
import NcEmptyContent from '@nextcloud/vue/components/NcEmptyContent'
import NcLoadingIcon from '@nextcloud/vue/components/NcLoadingIcon'
import { api, domain, imageUrl, ApiError } from './api'
import {
  catalogueSchema,
  nutritionSchema,
  recipeRecordSchema,
  recipesSchema,
  displayLinesSchema,
} from './contracts'
import type { Recipe } from './contracts'
import { homes, useTask, loadCatalogue } from './state'
import { servingCount, exact, locale, parseGrams, t } from './i18n'
import { mdiInboxArrowDown, mdiPlus, mdiSilverwareForkKnife } from '@mdi/js'
import Icon from './Icon.vue'
import { foldSearch } from './ingredient-search'
import { useUnsavedChanges } from './useUnsavedChanges'
import Nutrition from './Nutrition.vue'
import RecipeStructureEditor from './RecipeStructureEditor.vue'
import ImportEntry from './ImportEntry.vue'
import RecipeCapture from './RecipeCapture.vue'
import { suggestionsSchema } from './suggestion-api'
import RecipeRate from './RecipeRate.vue'
import StarAverage from './StarAverage.vue'
import { textLines, type TextRecipe } from './recipe-text'
import { recipeRatingsSchema, type RecipeRatings } from './feedback-api'
import ImportEvidence from './ImportEvidence.vue'
import NcCheckboxRadioSwitch from '@nextcloud/vue/components/NcCheckboxRadioSwitch'
import {
  reviewedDraft,
  type ImportPreview,
  type ImportReview,
  type ImportSource,
} from './recipe-import'
import RecipeContents from './RecipeContents.vue'
import RecipeOriginEditor from './RecipeOriginEditor.vue'
import ShareControls from './ShareControls.vue'
import IngredientEditor from './IngredientEditor.vue'
import { conversionsSchema, estimateVersion } from './quantity-api'
import type { LineDraft } from './quantity-api'
const route = useRoute(),
  router = useRouter()
const home = computed(() => String(route.params.home))
const capturing = computed(() => route.params.id === 'add')
const importing = computed(
  () => route.params.id === 'import' || (capturing.value && importReview.value !== undefined),
)
const importUrl = ref(''),
  importReview = ref<ImportReview>(),
  importReviewed = ref(false)
const sourceLines = ref<Record<string, string>>({})
type RecipeBody = Omit<Recipe, 'lines'> & {
  lines: Array<Omit<Recipe['lines'][number], 'grams'> & { grams?: string }>
}
const importSubmission = ref<{
  preview_id: string
  candidate: number
  idempotency_key: string
  reviewed: true
  recipe: RecipeBody
}>()
const importEvidence = computed<ImportSource | undefined>(() => {
  const review = importReview.value,
    original = review?.preview.candidates[review.candidate]
  return review && original
    ? {
        requested_url: review.preview.requested_url,
        final_url: review.preview.final_url,
        method: review.preview.method,
        retrieved_at: review.preview.retrieved_at,
        importer_version: 'schema-recipe-1',
        original,
      }
    : undefined
})
watch(importUrl, () => {
  if (importing.value) dirty.value = true
})
function reviewImport(preview: ImportPreview, candidate: number) {
  const review = { preview, candidate, key: crypto.randomUUID() }
  const prepared = reviewedDraft(review, locale.value)
  for (const line of prepared.lines) if (line.input) line.input = exact(line.input)
  importReview.value = review
  draft.value = prepared.recipe
  lineDrafts.value = prepared.lines
  sourceLines.value = prepared.sourceLines
  importReviewed.value = false
  dirty.value = true
  void nextTick(() => document.querySelector<HTMLElement>('.recipe-editor-header h1')?.focus())
}

const reviewedSuggestion = ref('')
/** A saved suggestion leaves the inbox; failing to remove it never fails the save. */
async function settleSuggestion() {
  const id = reviewedSuggestion.value
  reviewedSuggestion.value = ''
  if (!id) return
  try {
    await api(request(`/api/household/suggestions/${id}`), z.object({ discarded: z.string() }), {
      method: 'DELETE',
    })
  } catch {
    // It stays in the inbox and can be discarded there.
  }
}
function captured(recipe: TextRecipe, preview?: ImportPreview, suggestion?: string) {
  reviewedSuggestion.value = suggestion ?? ''
  const prepared = textLines(recipe, catalogue.value?.ingredients ?? [], conversions.value)
  if (preview) importReview.value = { preview, candidate: 0, key: crypto.randomUUID() }
  draft.value = {
    title: recipe.title,
    author: '',
    language: locale.value,
    servings: recipe.servings ?? 0,
    preparation: 'as_recorded',
    ...(preview?.capture
      ? { origin: { kind: 'captured', source_image_id: preview.capture.image_id } }
      : preview
        ? { origin: { kind: 'imported', source_url: preview.requested_url } }
        : {}),
    lines: [],
    parts: [],
    steps: recipe.steps.map((instruction) => ({
      part_id: null,
      instruction,
      active_seconds: 0,
      passive_seconds: 0,
      ingredient_line_ids: [],
      prepared_parts: [],
    })),
  }
  lineDrafts.value = prepared.lines
  sourceLines.value = prepared.sourceLines
  importReviewed.value = false
  dirty.value = true
  void nextTick(() => document.querySelector<HTMLElement>('.recipe-editor-header h1')?.focus())
}
const waiting = ref(0)
async function refreshWaiting() {
  try {
    waiting.value = (
      await api(domain(home.value, '/api/household/suggestions'), suggestionsSchema)
    ).suggestions.length
  } catch {
    waiting.value = 0
  }
}
const ratings = ref<RecipeRatings>({})
async function refreshRatings() {
  const generation = loadGeneration
  try {
    const rated = await api(request('/api/household/recipe-ratings'), recipeRatingsSchema)
    if (generation === loadGeneration) ratings.value = rated.recipes
  } catch {
    /* Ratings are an optional overview; the recipe itself stays usable. */
  }
}
const sort = ref<'title' | 'rating' | 'recent'>('title')
const writable = computed(() => homes.value.some((h) => h.id === home.value && h.role !== 'reader'))
watch(
  [() => route.params.id, writable, home],
  ([id, canWrite]) => {
    if (!id && canWrite) void refreshWaiting()
  },
  { immediate: true },
)
const records = ref<z.infer<typeof recipesSchema>>()
const selected = ref<z.infer<typeof recipeRecordSchema>>()
const latestRevision = ref<number>()
const historical = computed(() =>
  Boolean(
    selected.value &&
    latestRevision.value !== undefined &&
    selected.value.revision !== latestRevision.value,
  ),
)
const sourceOrigin = computed(() => selected.value?.sharing_origin ?? selected.value?.recipe.origin)
const owner = computed(() => homes.value.some((h) => h.id === home.value && h.role === 'owner'))
const catalogue = ref<z.infer<typeof catalogueSchema>>()
const draft = ref<Recipe>()
const conversions = ref<z.infer<typeof conversionsSchema>>({ entries: [] })
const lineDrafts = ref<LineDraft[]>([])
const creatingIngredient = ref<{ index: number; name: string } | null>(null)
async function ingredientCreated(id: string) {
  const index = creatingIngredient.value?.index
  catalogue.value = await loadCatalogue(home.value)
  const line = index === undefined ? undefined : lineDrafts.value[index]
  if (line) {
    line.ingredient_id = id
    line.evidence = null
    line.mode = 'manual'
    line.density = ''
    line.spoon = ''
    line.invalidFields = []
  }
  creatingIngredient.value = null
  dirty.value = true
}
const editing = computed(
  () =>
    (route.params.id === 'new' || capturing.value || importing.value || route.query.edit === '1') &&
    !historical.value,
)
const dirty = ref(false),
  validation = ref(''),
  previewCount = ref(1)
watch(
  [draft, lineDrafts],
  () => {
    if (editing.value && draft.value) {
      dirty.value = true
      importReviewed.value = false
    }
  },
  { deep: true, flush: 'sync' },
)
const preview = ref<z.infer<typeof nutritionSchema>>()
const scaledLines = ref<z.infer<typeof displayLinesSchema>>()
const displayUnit = ref<'g' | 'kg'>('g')
try {
  if (localStorage.getItem('mealshop.recipeDisplayUnit') === 'kg') displayUnit.value = 'kg'
} catch {
  /* Preference remains available in memory. */
}
watch(displayUnit, () => {
  try {
    localStorage.setItem('mealshop.recipeDisplayUnit', displayUnit.value)
  } catch {
    /* In-memory fallback. */
  }
  if (selected.value && !editing.value) {
    if (preview.value) void scale()
    else void load()
  }
})
const { busy, error, run, errorMessage } = useTask()
const listPath = computed(() => `/h/${home.value}/recipes`)
const search = computed({
  get: () => (typeof route.query.q === 'string' ? route.query.q : ''),
  set: (q: string) => {
    void router.replace({ query: { ...route.query, q: q || undefined } })
  },
})
const average = (id: string) => {
  const rated = ratings.value[id]
  return rated?.household_count
    ? rated.household_sum / rated.household_count
    : rated?.person_count
      ? rated.person_sum / rated.person_count
      : 0
}
const matchingRecipes = computed(() => {
  const found =
    records.value?.recipes.filter((record) =>
      search.value
        .trim()
        .split(/\s+/)
        .every((term) => foldSearch(record.title).includes(foldSearch(term))),
    ) ?? []
  if (sort.value === 'title')
    return [...found].sort((a, b) => a.title.localeCompare(b.title, locale.value))
  return [...found].sort((a, b) =>
    sort.value === 'rating'
      ? average(b.id) - average(a.id)
      : (ratings.value[b.id]?.last_date ?? '').localeCompare(ratings.value[a.id]?.last_date ?? ''),
  )
})
const confirmDiscard = useUnsavedChanges(() => dirty.value && creatingIngredient.value === null)
async function reload() {
  if (confirmDiscard()) await load()
}
const request = (path: string) => domain(home.value, path)
let loadGeneration = 0
onBeforeUnmount(() => {
  loadGeneration += 1
})
async function load() {
  const generation = ++loadGeneration
  importReview.value = undefined
  importSubmission.value = undefined
  importReviewed.value = false
  sourceLines.value = {}
  dirty.value = false
  selected.value = undefined
  latestRevision.value = undefined
  draft.value = undefined
  records.value = undefined
  const isEditing = editing.value
  await run(async () => {
    validation.value = ''
    preview.value = undefined
    scaledLines.value = undefined
    const id = typeof route.params.id === 'string' ? route.params.id : ''
    if (!id) {
      const [list, rated] = await Promise.all([
        api(request('/api/recipes'), recipesSchema),
        api(request('/api/household/recipe-ratings'), recipeRatingsSchema),
      ])
      if (generation !== loadGeneration) return
      records.value = list
      ratings.value = rated.recipes
      selected.value = undefined
      draft.value = undefined
      return
    }
    if (isEditing) {
      const data = await Promise.all([
        loadCatalogue(home.value),
        api('/api/conversions', conversionsSchema),
      ])
      if (generation !== loadGeneration) return
      catalogue.value = data[0]
      conversions.value = data[1]
    }
    if (id === 'import' || id === 'add') return
    if (id === 'new') {
      draft.value = {
        title: '',
        author: '',
        language: locale.value,
        servings: 1,
        preparation: 'as_recorded',
        lines: [],
        steps: [],
        parts: [],
      }
      selected.value = undefined
    } else {
      const revision = typeof route.query.revision === 'string' ? route.query.revision : undefined
      const query = new URLSearchParams({
        display_unit: displayUnit.value,
        ...(revision ? { revision } : {}),
      })
      const record = await api(
        request(`/api/recipes/${encodeURIComponent(id)}?${query}`),
        recipeRecordSchema,
      )
      const current = revision
        ? await api(request(`/api/recipes/${encodeURIComponent(id)}`), recipeRecordSchema)
        : record
      if (generation !== loadGeneration) return
      latestRevision.value = current.revision
      selected.value = record
      void refreshRatings()
      previewCount.value = selected.value.recipe.servings
      draft.value = structuredClone(toRaw(selected.value.recipe))
    }
    lineDrafts.value =
      draft.value?.lines.map((l) => ({
        id: l.id ?? `line-${crypto.randomUUID()}`,
        part_id: l.part_id ?? null,
        prepared_part: l.prepared_part ?? null,
        extensions: structuredClone(toRaw(l.extensions ?? [])),
        ingredient_id: l.ingredient_id,
        input: exact(l.quantity?.amount ?? l.grams ?? null),
        unit: l.quantity?.unit ?? 'g',
        evidence: l.conversion ? structuredClone(toRaw(l.conversion)) : null,
        mode: l.conversion
          ? l.conversion.source_url
            ? 'saved'
            : 'own'
          : l.grams === undefined
            ? 'own'
            : 'manual',
        density: l.conversion ? exact(l.conversion.grams_per_base_unit) : '',
        estimated: l.conversion?.version.startsWith(estimateVersion) ?? false,
        spoon: l.conversion?.millilitres_per_spoon ? exact(l.conversion.millilitres_per_spoon) : '',
        invalidFields: [],
      })) ?? []
    dirty.value = false
  })
  if (generation === loadGeneration) {
    await nextTick()
    document.querySelector<HTMLElement>('.mealshop h1')?.focus()
  }
}
watch([() => route.params.id, () => route.query.edit, () => route.query.revision], load)
onMounted(load)
function removeImage() {
  if (!draft.value) return
  draft.value.image_id = null
  dirty.value = true
}
async function uploadImage(event: Event) {
  if (!(event.target instanceof HTMLInputElement) || !draft.value) return
  const file = event.target.files?.[0]
  event.target.value = ''
  if (!file) return
  if (
    file.size > 5 * 1024 * 1024 ||
    !['image/jpeg', 'image/png', 'image/webp'].includes(file.type)
  ) {
    validation.value = t('imageTooLarge')
    return
  }
  const current = draft.value
  await run(async () => {
    const result = await api(request('/api/household/images'), z.object({ id: z.string() }), {
      method: 'POST',
      data: file,
      contentType: file.type,
    })
    if (draft.value === current) {
      current.image_id = result.id
      dirty.value = true
      validation.value = ''
    }
  })
}
async function sendImport() {
  const submission = importSubmission.value
  if (!submission) return
  const generation = loadGeneration
  const path = listPath.value
  await run(async () => {
    try {
      const result = await api(request('/api/household/imports'), recipeRecordSchema, {
        method: 'POST',
        data: submission,
      })
      if (generation !== loadGeneration) return
      dirty.value = false
      selected.value = result
      await settleSuggestion()
      await router.push(`${path}/${result.id}`)
    } catch (error) {
      if (generation !== loadGeneration) return
      if (error instanceof ApiError && [401, 403, 422].includes(error.status)) {
        importSubmission.value = undefined
        importReviewed.value = false
      }
      throw error
    }
  })
}
async function save() {
  if (busy.value) return
  if (importSubmission.value) {
    await sendImport()
    return
  }
  if (importing.value && !importReviewed.value) {
    validation.value = t('importReviewed')
    return
  }
  const recipe = draft.value
  if (!recipe) return
  validation.value = ''
  const lines: Array<Omit<Recipe['lines'][number], 'grams'> & { grams?: string }> = []
  for (const line of lineDrafts.value) {
    const amount = parseGrams(line.input)
    if (!amount || line.invalidFields.length) {
      validation.value = t(
        line.invalidFields.includes('temperature') ? 'temperatureError' : 'quantityError',
      )
      return
    }
    if (line.unit === 'g' || line.unit === 'kg') {
      lines.push({
        extensions: structuredClone(toRaw(line.extensions ?? [])),
        id: line.id,
        part_id: line.part_id,
        prepared_part: line.prepared_part,
        ingredient_id: line.ingredient_id,
        quantity: { amount, unit: line.unit },
      })
      continue
    }
    if (line.mode === 'own') {
      const weight = parseGrams(line.density)
      if (!weight && line.density.trim()) {
        validation.value = t('ownWeightRequired')
        return
      }
      // No weight is not an error: the quantity is kept and nutrition says it is incomplete.
      if (!weight) {
        lines.push({
          extensions: structuredClone(toRaw(line.extensions ?? [])),
          id: line.id,
          part_id: line.part_id,
          prepared_part: line.prepared_part,
          ingredient_id: line.ingredient_id,
          quantity: { amount, unit: line.unit },
        })
        continue
      }
      lines.push({
        extensions: structuredClone(toRaw(line.extensions ?? [])),
        id: line.id,
        part_id: line.part_id,
        prepared_part: line.prepared_part,
        ingredient_id: line.ingredient_id,
        quantity: { amount, unit: line.unit },
        conversion: {
          ingredient_id: line.ingredient_id,
          form: catalogue.value?.ingredients.find((i) => i.id === line.ingredient_id)?.form ?? '',
          source_url: '',
          version: `${line.estimated ? estimateVersion : 'household declaration'} ${new Date().toISOString().slice(0, 10)}`,
          uncertainty: line.estimated
            ? 'General estimate accepted by the household: assumes water density (1 g per ml) and metric 5/15 ml spoons. Powders weigh less, syrups more; not a source record.'
            : 'Weighed or estimated by the household; not a source record.',
          grams_per_base_unit: weight,
          input_unit: line.unit,
          spoon_standard: null,
          millilitres_per_spoon: null,
        },
      })
      continue
    }
    const evidence = line.evidence ? structuredClone(toRaw(line.evidence)) : null
    if (!evidence) {
      validation.value = t('conversionHelp')
      return
    }
    if (line.mode === 'manual') {
      const density = parseGrams(line.density)
      const spoon = line.spoon ? parseGrams(line.spoon) : null
      if (!density || (['tsp', 'tbsp'].includes(line.unit) && !spoon)) {
        validation.value = t('quantityError')
        return
      }
      evidence.ingredient_id = line.ingredient_id
      evidence.form =
        catalogue.value?.ingredients.find((i) => i.id === line.ingredient_id)?.form ?? ''
      evidence.grams_per_base_unit = density
      evidence.millilitres_per_spoon = spoon
    }
    lines.push({
      extensions: structuredClone(toRaw(line.extensions ?? [])),
      id: line.id,
      part_id: line.part_id,
      prepared_part: line.prepared_part,
      ingredient_id: line.ingredient_id,
      quantity: { amount, unit: line.unit },
      conversion: evidence,
    })
  }
  if (
    !recipe.title.trim() ||
    !lines.length ||
    lines.some((l) => !l.ingredient_id) ||
    !Number.isInteger(Number(recipe.servings)) ||
    Number(recipe.servings) < 1
  ) {
    validation.value = t('required')
    return
  }
  const body: RecipeBody = {
    ...recipe,
    servings: Number(recipe.servings),
    lines,
    steps: recipe.steps.map((s) => ({
      ...s,
      active_seconds: Number(s.active_seconds),
      passive_seconds: Number(s.passive_seconds),
    })),
  }
  if (importReview.value) {
    importSubmission.value = {
      preview_id: importReview.value.preview.preview_id,
      candidate: importReview.value.candidate,
      idempotency_key: importReview.value.key,
      reviewed: true,
      recipe: structuredClone(toRaw(body)),
    }
    await sendImport()
    return
  }
  await run(async () => {
    const result = await api(
      request(selected.value ? `/api/recipes/${selected.value.id}` : '/api/recipes'),
      recipeRecordSchema,
      {
        method: selected.value ? 'PUT' : 'POST',
        data: selected.value ? { expected_revision: selected.value.revision, recipe: body } : body,
      },
    )
    dirty.value = false
    selected.value = result
    await settleSuggestion()
    await router.push({
      path: `${listPath.value}/${result.id}`,
      query: { q: search.value || undefined },
    })
  })
}
async function scale() {
  if (!selected.value) return
  await run(async () => {
    const result = await api(
      request(
        `/api/recipes/${selected.value?.id}/scale?servings=${previewCount.value}&revision=${selected.value?.revision}&display_unit=${displayUnit.value}`,
      ),
      z.object({
        nutrition: nutritionSchema,
        display_lines: displayLinesSchema,
        lines: z.array(z.object({ ingredient_id: z.string(), grams: z.string().optional() })),
      }),
    )
    preview.value = result.nutrition
    scaledLines.value = result.display_lines
  })
}
</script>
<template>
  <header v-if="route.params.id && !capturing && !selected && !draft && !busy" class="page-header">
    <h1 tabindex="-1">{{ t(importing ? 'importRecipe' : 'recipes') }}</h1>
    <NcButton :to="listPath">{{ t('back') }}</NcButton>
  </header>
  <NcNoteCard v-if="error" type="error" role="alert"
    >{{ errorMessage(error)
    }}<NcButton :disabled="busy" @click="reload">{{
      t(importing ? 'importStartAgain' : dirty ? 'reloadSaved' : 'retry')
    }}</NcButton></NcNoteCard
  >
  <NcLoadingIcon v-if="busy" :aria-label="t('loading')" />
  <template v-if="!route.params.id">
    <header class="page-header">
      <div>
        <h1 tabindex="-1">{{ t('recipes') }}</h1>
        <p>{{ t('recipeIntro') }}</p>
      </div>
      <div v-if="writable && (records?.recipes.length || waiting)" class="actions">
        <NcButton v-if="waiting" :to="`${listPath}/add`" class="waiting-suggestions"
          ><template #icon><Icon :path="mdiInboxArrowDown" /></template>{{ waiting }}
          {{ t('suggestionWaiting') }}</NcButton
        >
        <NcButton v-if="records?.recipes.length" variant="primary" :to="`${listPath}/add`"
          ><template #icon><Icon :path="mdiPlus" /></template>{{ t('addRecipe') }}</NcButton
        >
      </div>
    </header>
    <div v-if="records?.recipes.length" class="toolbar">
      <NcTextField
        v-model="search"
        type="search"
        :label="t('searchRecipes')"
        :show-trailing-button="Boolean(search)"
        trailing-button-icon="close"
        :trailing-button-label="t('clearSearch')"
        @trailing-button-click="search = ''"
      />
      <label class="field recipe-sort"
        >{{ t('sortRecipes')
        }}<select v-model="sort">
          <option value="title">{{ t('sortTitle') }}</option>
          <option value="rating">{{ t('sortRating') }}</option>
          <option value="recent">{{ t('sortRecent') }}</option>
        </select></label
      >
      <p role="status">{{ t('recipes') }}: {{ matchingRecipes.length }}</p>
    </div>
    <NcEmptyContent
      v-if="records && !records.recipes.length"
      :name="t('noRecipes')"
      :description="t('noRecipesText')"
    >
      <template v-if="writable" #action
        ><NcButton variant="primary" :to="`${listPath}/add`">{{
          t('addRecipe')
        }}</NcButton></template
      >
    </NcEmptyContent>
    <NcEmptyContent
      v-if="records?.recipes.length && !matchingRecipes.length"
      :name="t('noResults')"
    >
      <template #action
        ><NcButton @click="search = ''">{{ t('clearSearch') }}</NcButton></template
      >
    </NcEmptyContent>
    <ul v-if="records" class="record-list recipe-cards">
      <li v-for="record in matchingRecipes" :key="record.id">
        <RouterLink :to="{ path: `${listPath}/${record.id}`, query: route.query }"
          ><img
            v-if="record.image_id"
            :src="imageUrl(home, record.image_id)"
            alt=""
            class="recipe-card-image"
            loading="lazy"
          /><span v-else class="recipe-card-image placeholder" aria-hidden="true"
            ><Icon :path="mdiSilverwareForkKnife"
          /></span>
          <div>
            <strong :lang="record.language">{{ record.title }}</strong><StarAverage
              v-if="ratings[record.id]?.household_count"
              :sum="ratings[record.id]?.household_sum ?? 0"
              :count="ratings[record.id]?.household_count ?? 0"
            /><StarAverage
              v-else-if="ratings[record.id]?.person_count"
              :sum="ratings[record.id]?.person_sum ?? 0"
              :count="ratings[record.id]?.person_count ?? 0"
            /><span
              >{{ servingCount(record.servings)
              }}<template v-if="ratings[record.id]?.cooked">
                · {{ t('cookedCount') }} {{ ratings[record.id]?.cooked }}×</template
              ></span
            ><span v-if="record.language !== locale" class="muted"
              >{{ t('originalLanguage') }}:
              {{ record.language === 'de' ? 'Deutsch' : 'English' }}</span
            >
          </div></RouterLink
        >
      </li>
    </ul>
  </template>
  <RecipeCapture
    v-else-if="capturing && !draft && catalogue"
    :home="home"
    :list-path="listPath"
    @captured="captured"
    @changed="dirty = true"
  />
  <ImportEntry
    v-else-if="importing && !draft"
    v-model="importUrl"
    :home="home"
    :writable="writable"
    @review="reviewImport"
    @changed="dirty = true"
  />
  <template v-else-if="editing && draft">
    <NcButton
      :disabled="busy"
      :to="{
        path: selected ? `${listPath}/${selected.id}` : listPath,
        query: { q: search || undefined },
      }"
      >{{ t('cancel') }}</NcButton
    >
    <header class="page-header recipe-editor-header">
      <h1 tabindex="-1">
        {{
          capturing
            ? t('captureReviewTitle')
            : importing
              ? t('importReviewTitle')
              : selected
                ? t('edit')
                : t('newRecipe')
        }}
      </h1>
      <NcButton
        variant="primary"
        type="submit"
        form="mealshop-recipe-form"
        :disabled="busy || !writable || (importing && !importReviewed && !importSubmission)"
        >{{
          busy
            ? t('saving')
            : importSubmission
              ? t('importRetry')
              : importing
                ? t('importSave')
                : t('save')
        }}</NcButton
      >
    </header>
    <NcNoteCard v-if="capturing" type="info">{{ t('captureReviewHelp') }}</NcNoteCard>
    <NcNoteCard v-else-if="importReview" type="info">{{ t('importReviewHelp') }}</NcNoteCard>
    <NcNoteCard v-if="importSubmission" type="warning">{{ t('importFrozen') }}</NcNoteCard>
    <NcNoteCard v-if="validation" type="error" role="alert">{{ validation }}</NcNoteCard>
    <form
      id="mealshop-recipe-form"
      class="recipe-editor"
      @submit.prevent="save"
      @input="dirty = true"
      @change="dirty = true"
    >
      <fieldset class="editor-fields" :disabled="busy || !writable || Boolean(importSubmission)">
        <div class="recipe-title-row">
          <NcTextField v-model="draft.title" :label="t('title')" required maxlength="200" />
          <div class="form-row recipe-basics">
            <NcTextField
              v-model="draft.servings"
              type="number"
              :label="t('servings')"
              min="1"
              max="1000000"
              step="1"
              required
              :helper-text="!Number(draft.servings) ? t('servingsQuestion') : undefined"
            /><label class="field"
              >{{ t('language')
              }}<select v-model="draft.language">
                <option value="en">English</option>
                <option value="de">Deutsch</option>
              </select></label
            >
          </div>
        </div>
        <RecipeStructureEditor
          v-if="catalogue"
          v-model:recipe="draft"
          v-model:lines="lineDrafts"
          :catalogue="catalogue"
          :conversions="conversions"
          :invalid="Boolean(validation)"
          :source-lines="sourceLines"
          @changed="dirty = true"
          @create="(index, name) => (creatingIngredient = { index, name })"
        />
        <section class="recipe-metadata editor-section">
          <h2>{{ t('optionalDetails') }}</h2>
          <div class="editor-fields">
            <NcTextField
              v-model="draft.author"
              :label="t('author')"
              :helper-text="t('optional')"
              maxlength="200"
            />
            <RecipeOriginEditor
              v-model="draft.origin"
              :locked="
                importing || sourceOrigin?.kind === 'imported' || sourceOrigin?.kind === 'captured'
              "
              @update:model-value="dirty = true"
            />
            <fieldset class="recipe-image-editor">
              <legend>{{ t('image') }}</legend>
              <img
                v-if="draft.image_id"
                :src="imageUrl(home, draft.image_id)"
                :alt="draft.title"
                class="recipe-image"
              />
              <label class="field"
                >{{ t('image')
                }}<input
                  type="file"
                  accept="image/jpeg,image/png,image/webp"
                  :disabled="busy"
                  @change="uploadImage"
              /></label>
              <p class="muted">{{ t('imageHelp') }}</p>
              <NcButton v-if="draft.image_id" @click="removeImage">{{ t('removeImage') }}</NcButton>
            </fieldset>
            <label class="field"
              >{{ t('preparation')
              }}<select v-model="draft.preparation">
                <option value="as_recorded">{{ t('asRecorded') }}</option>
                <option value="cooking_unmodelled">{{ t('cooking') }}</option>
              </select></label
            >
          </div>
        </section>
      </fieldset>
      <ImportEvidence
        v-if="importEvidence"
        :source="importEvidence"
        :source-image="
          importEvidence.capture ? imageUrl(home, importEvidence.capture.image_id) : undefined
        "
      />
      <NcCheckboxRadioSwitch
        v-if="importReview"
        v-model="importReviewed"
        :disabled="busy || !writable || Boolean(importSubmission)"
        >{{ t('importReviewed') }}</NcCheckboxRadioSwitch
      >
    </form>
  </template>
  <template v-else-if="selected">
    <NcButton
      :to="
        typeof route.query.collection === 'string'
          ? {
              path: `/h/${home}/collections/${route.query.collection}`,
              query: { page: route.query.collectionPage },
            }
          : typeof route.query.history === 'string'
            ? { path: `/h/${home}/history/${encodeURIComponent(route.query.history)}` }
            : route.query.assistant === '1'
              ? { path: `/h/${home}/assistants` }
              : { path: listPath, query: { q: search || undefined } }
      "
      >{{ t('back') }}</NcButton
    >
    <NcNoteCard v-if="historical" type="info"
      >{{ t('historicalRecipeHelp') }}
      <NcButton :to="{ query: { ...route.query, revision: undefined, edit: undefined } }">{{
        t('currentRecipe')
      }}</NcButton></NcNoteCard
    >
    <header class="page-header">
      <div>
        <h1 tabindex="-1" :lang="selected.recipe.language">{{ selected.recipe.title }}</h1>
        <p v-if="selected.recipe.language !== locale" class="muted">
          {{ t('originalLanguage') }}:
          {{ selected.recipe.language === 'de' ? 'Deutsch' : 'English' }}
        </p>
        <p>
          <template v-if="selected.recipe.author">{{ selected.recipe.author }} · </template
          >{{ t('revision') }} {{ selected.revision }} ·
          {{ servingCount(selected.recipe.servings) }}
        </p>
        <p v-if="ratings[selected.id]?.cooked" class="recipe-rating-line">
          <StarAverage
            v-if="ratings[selected.id]?.household_count"
            :sum="ratings[selected.id]?.household_sum ?? 0"
            :count="ratings[selected.id]?.household_count ?? 0"
          /><StarAverage
            v-else
            :sum="ratings[selected.id]?.person_sum ?? 0"
            :count="ratings[selected.id]?.person_count ?? 0"
          /><RouterLink :to="{ path: `/h/${home}/history`, query: { q: selected.recipe.title } }"
            >{{ t('cookedCount') }} {{ ratings[selected.id]?.cooked }}×</RouterLink
          >
        </p>
      </div>
      <div class="toolbar">
        <ShareControls
          v-if="owner"
          :home="home"
          :title="selected.recipe.title"
          :resource="{ kind: 'recipe', recipe_id: selected.id, revision: selected.revision }"
          :source-only="sourceOrigin?.kind === 'imported' || sourceOrigin?.kind === 'captured'"
        /><NcButton
          v-if="writable && sourceOrigin?.kind !== 'imported' && sourceOrigin?.kind !== 'captured'"
          :to="{
            path: `/h/${home}/recipe-server`,
            query: { recipe: selected.id, revision: selected.revision },
          }"
          >{{ t('rsShareButton') }}</NcButton
        ><NcButton v-if="writable && !historical" :to="{ query: { ...route.query, edit: '1' } }">{{
          t('edit')
        }}</NcButton>
      </div>
    </header>
    <p v-if="sourceOrigin?.kind === 'imported'">
      <a :href="sourceOrigin.source_url" target="_blank" rel="noopener noreferrer nofollow">{{
        t('originalRecipe')
      }}</a>
    </p>
    <img
      v-if="selected.recipe.image_id"
      :src="imageUrl(home, selected.recipe.image_id)"
      :alt="selected.recipe.title"
      class="recipe-image"
    />
    <div class="recipe-reading-toolbar">
      <form class="recipe-scale" @submit.prevent="scale">
        <NcTextField
          v-model="previewCount"
          type="number"
          :label="t('previewServings')"
          min="1"
          max="1000000"
          step="1"
          required
        /><NcButton type="submit" :disabled="busy">{{ t('preview') }}</NcButton>
      </form>

      <label class="field"
        >{{ t('displayUnit')
        }}<select v-model="displayUnit" :aria-label="t('displayUnit')">
          <option value="g">g</option>
          <option value="kg">kg</option>
        </select></label
      >

      <NcButton
        v-if="writable && selected.recipe.steps.length"
        :to="{
          path: `/h/${home}/cooking/new`,
          query: { recipe: selected.id, revision: selected.revision, servings: previewCount },
        }"
        >{{ t('cookNew') }}</NcButton
      >
    </div>
    <RecipeRate
      v-if="writable && !historical"
      :home="home"
      :recipe="selected"
      @saved="refreshRatings"
    />
    <RecipeContents :record="selected" :lines="scaledLines ?? selected.display_lines" />
    <Nutrition :value="preview ?? selected.nutrition" />
    <ImportEvidence
      v-if="selected.import_source"
      :source="selected.import_source"
      :source-image="
        selected.import_source.capture
          ? imageUrl(home, selected.import_source.capture.image_id)
          : undefined
      "
      with-text
    />
  </template>
  <IngredientEditor
    v-if="creatingIngredient !== null && catalogue"
    :home="home"
    :initial-name="creatingIngredient.name"
    :parent-dirty="dirty"
    :catalogue="catalogue"
    @close="creatingIngredient = null"
    @saved="ingredientCreated"
  />
</template>
