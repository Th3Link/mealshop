<script setup lang="ts">
import { ref } from 'vue'
import NcButton from '@nextcloud/vue/components/NcButton'
import NcNoteCard from '@nextcloud/vue/components/NcNoteCard'
import NcEmptyContent from '@nextcloud/vue/components/NcEmptyContent'
import LabeledField from './LabeledField.vue'
import { useTask } from './state'
import { locale, t } from './i18n'
import { loadPublished, loadPublishedRecipe } from './interdata-api'
import type { PublishedList, PublishedRecipe } from './interdata-api'
import { publishedToText } from './published-recipe'
import type { TextRecipe } from './recipe-text'

const props = defineProps<{ home: string }>()
const emit = defineEmits<{ picked: [recipe: TextRecipe]; back: [] }>()
const { busy, error, run, errorMessage } = useTask()
const words = ref(''),
  language = ref(''),
  list = ref<PublishedList>(),
  more = ref<PublishedList['items']>([]),
  opened = ref<PublishedRecipe>(),
  searched = ref(false)

async function search() {
  opened.value = undefined
  await run(async () => {
    list.value = await loadPublished(props.home, words.value, null, language.value)
    more.value = []
    searched.value = true
  })
}
async function next() {
  const after = list.value?.next
  if (!after || !list.value) return
  await run(async () => {
    const page = await loadPublished(props.home, words.value, after, language.value)
    more.value = [...more.value, ...list.value!.items]
    list.value = page
  })
}
async function open(id: string) {
  await run(async () => {
    opened.value = await loadPublishedRecipe(props.home, id)
  })
}
const stamp = (seconds: number) =>
  new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium' }).format(new Date(seconds * 1000))
const lineText = (line: { text?: string; amount?: string; unit?: string }) =>
  line.text ?? [line.amount, line.unit].filter(Boolean).join(' ')
</script>
<template>
  <section class="recipe-capture published-recipes">
    <header class="page-header">
      <div>
        <h1 tabindex="-1">{{ t('pubTitle') }}</h1>
        <p>{{ t('pubHelp') }}</p>
      </div>
      <NcButton @click="emit('back')">{{ t('back') }}</NcButton>
    </header>
    <NcNoteCard v-if="error" type="error" role="alert">{{ errorMessage(error) }}</NcNoteCard>
    <form class="pub-search" role="search" @submit.prevent="search">
      <LabeledField v-model="words" :label="t('pubSearch')" maxlength="100" />
      <label class="field"
        >{{ t('pubLanguage') }}
        <select v-model="language">
          <option value="">{{ t('pubAnyLanguage') }}</option>
          <option value="de">Deutsch</option>
          <option value="en">English</option>
        </select>
      </label>
      <NcButton type="submit" variant="primary" :disabled="busy">{{
        t('pubSearchButton')
      }}</NcButton>
    </form>
    <NcEmptyContent
      v-if="searched && list && !list.items.length && !more.length"
      :name="t('pubEmpty')"
    />
    <ul v-if="list && (list.items.length || more.length)" class="rs-list">
      <li v-for="entry in [...more, ...list.items]" :key="entry.id">
        <div class="rs-row">
          <div>
            <strong :lang="entry.language ?? undefined">{{ entry.title }}</strong>
            <small class="muted"
              >{{ stamp(entry.published_at)
              }}<template v-if="entry.language">
                · {{ entry.language.toUpperCase() }}</template
              ></small
            >
          </div>
          <NcButton
            :disabled="busy"
            :aria-label="`${t('pubOpen')}: ${entry.title}`"
            @click="open(entry.id)"
            >{{ t('pubOpen') }}</NcButton
          >
        </div>
      </li>
    </ul>
    <NcButton v-if="list?.next" :disabled="busy" @click="next">{{ t('pubMore') }}</NcButton>
    <article v-if="opened" class="rs-card" aria-labelledby="pub-open">
      <h2 id="pub-open" :lang="opened.content.language">{{ opened.content.title }}</h2>
      <p class="muted">{{ t('pubLicence') }}</p>
      <p v-if="opened.content.servings" :lang="locale">
        {{ t('rsServings') }}: {{ opened.content.servings }}
      </p>
      <div :lang="opened.content.language">
        <ul>
          <li v-for="(line, index) in opened.content.ingredients" :key="index">
            {{ lineText(line) }}
          </li>
        </ul>
        <ol>
          <li v-for="(step, index) in opened.content.steps" :key="index">
            <strong v-if="step.section">{{ step.section }}: </strong>{{ step.text }}
          </li>
        </ol>
      </div>
      <p class="muted">{{ t('pubReviewNote') }}</p>
      <NcButton
        variant="primary"
        :disabled="busy"
        @click="emit('picked', publishedToText(opened))"
        >{{ t('pubUse') }}</NcButton
      >
    </article>
  </section>
</template>
