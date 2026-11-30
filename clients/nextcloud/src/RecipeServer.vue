<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import NcButton from '@nextcloud/vue/components/NcButton'
import NcNoteCard from '@nextcloud/vue/components/NcNoteCard'
import NcEmptyContent from '@nextcloud/vue/components/NcEmptyContent'
import NcLoadingIcon from '@nextcloud/vue/components/NcLoadingIcon'
import NcCheckboxRadioSwitch from '@nextcloud/vue/components/NcCheckboxRadioSwitch'
import LabeledField from './LabeledField.vue'
import { currentUser, useTask } from './state'
import { locale, t } from './i18n'
import {
  askModel,
  decide,
  loadCase,
  loadChecks,
  loadLink,
  loadPreview,
  loadQueue,
  loadStats,
  loadUploads,
  sendUpload,
  storeTokens,
  withdraw,
} from './interdata-api'
import type { Case, Link, Preview, Queue, Report, Stats, Uploads, Verdict } from './interdata-api'

const route = useRoute(),
  router = useRouter()
const home = computed(() => String(route.params.home))
const { busy, error, run, errorMessage } = useTask()
const link = ref<Link>(),
  uploads = ref<Uploads>(),
  notice = ref('')

// Sharing one recipe: the recipe page links here with the revision to send.
const wanted = computed(() => {
  const recipe = route.query.recipe,
    revision = Number(route.query.revision)
  return typeof recipe === 'string' && Number.isInteger(revision) && revision > 0
    ? { recipe, revision }
    : undefined
})
const preview = ref<Preview>(),
  dedicated = ref(false)

const uploadToken = ref(''),
  moderatorToken = ref('')

const queue = ref<Queue>(),
  stats = ref<Stats>(),
  current = ref<Case>(),
  reviewer = ref(''),
  reason = ref('')
const checks = ref<Record<string, Report>>({})

const statusLabel = {
  received: 'rsStatusReceived',
  accepted: 'rsStatusAccepted',
  rejected: 'rsStatusRejected',
  returned: 'rsStatusReturned',
  withdrawn: 'rsStatusWithdrawn',
} as const
function stamp(seconds: number) {
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(
    new Date(seconds * 1000),
  )
}
const openFindings = (report?: Report) => report?.findings.filter((f) => f.open) ?? []
const lineText = (line: { text?: string; amount?: string; unit?: string }) =>
  line.text ?? [line.amount, line.unit].filter(Boolean).join(' ')

async function loadModeration() {
  if (!link.value?.owner || !link.value.moderation_ready) {
    queue.value = undefined
    stats.value = undefined
    return
  }
  ;[queue.value, stats.value] = await Promise.all([loadQueue(home.value), loadStats(home.value)])
}
async function load() {
  await run(async () => {
    link.value = await loadLink(home.value)
    uploads.value = await loadUploads(home.value)
    preview.value =
      wanted.value && link.value.writer
        ? await loadPreview(home.value, wanted.value.recipe, wanted.value.revision)
        : undefined
    dedicated.value = false
    await loadModeration()
  })
}
async function share() {
  const target = wanted.value
  if (!target || !dedicated.value) return
  await run(async () => {
    notice.value = ''
    const sent = await sendUpload(home.value, target.recipe, target.revision)
    notice.value = t(sent.repeated ? 'rsAlreadyUploaded' : 'rsUploaded')
    await router.replace({ query: {} })
    uploads.value = await loadUploads(home.value)
    await loadModeration()
  })
}
async function saveTokens() {
  const tokens = {
    ...(uploadToken.value ? { upload_token: uploadToken.value.trim() } : {}),
    ...(moderatorToken.value ? { moderator_token: moderatorToken.value.trim() } : {}),
  }
  await run(async () => {
    notice.value = ''
    const ready = await storeTokens(home.value, tokens)
    if (link.value) link.value = { ...link.value, ...ready }
    uploadToken.value = ''
    moderatorToken.value = ''
    notice.value = t('rsTokensSaved')
    uploads.value = await loadUploads(home.value)
    await loadModeration()
  })
}
async function removeToken(which: 'upload_token' | 'moderator_token') {
  await run(async () => {
    notice.value = ''
    const ready = await storeTokens(home.value, { [which]: '' })
    if (link.value) link.value = { ...link.value, ...ready }
    if (which === 'moderator_token') current.value = undefined
    notice.value = t('rsTokenRemoved')
    await loadModeration()
  })
}
async function toggleChecks(submission: string) {
  if (checks.value[submission]) {
    const rest = { ...checks.value }
    delete rest[submission]
    checks.value = rest
    return
  }
  await run(async () => {
    checks.value = { ...checks.value, [submission]: await loadChecks(home.value, submission) }
  })
}
async function open(id: string) {
  await run(async () => {
    notice.value = ''
    reason.value = ''
    current.value = await loadCase(home.value, id)
  })
}
async function settle(verdict: Verdict) {
  const id = current.value?.id
  if (!id) return
  await run(async () => {
    notice.value = ''
    await decide(home.value, id, verdict, reviewer.value.trim(), reason.value.trim())
    notice.value = t('rsDecided')
    reason.value = ''
    current.value = await loadCase(home.value, id)
    uploads.value = await loadUploads(home.value)
    await loadModeration()
  })
}
async function takeBack() {
  const id = current.value?.id
  if (!id) return
  await run(async () => {
    notice.value = ''
    await withdraw(home.value, id, reviewer.value.trim(), reason.value.trim())
    notice.value = t('rsWithdrawn')
    reason.value = ''
    current.value = await loadCase(home.value, id)
    uploads.value = await loadUploads(home.value)
  })
}
async function model(stage: 'micro' | 'frontier') {
  const id = current.value?.id
  if (!id) return
  await run(async () => {
    notice.value = ''
    await askModel(home.value, id, stage, reviewer.value.trim())
    current.value = await loadCase(home.value, id)
  })
}
const decided = computed(() => !!current.value?.decision)
const live = computed(() => !!current.value?.published && !current.value.withdrawal)
watch(reviewer, (name) => {
  try {
    localStorage.setItem('mealshop-reviewer', name)
  } catch {
    // The name is only a convenience; without storage it is typed again.
  }
})
watch(wanted, () => void load())
onMounted(async () => {
  let remembered = ''
  try {
    remembered = localStorage.getItem('mealshop-reviewer') ?? ''
  } catch {
    remembered = ''
  }
  await load()
  reviewer.value = remembered || currentUser.value
})
</script>
<template>
  <header class="page-header">
    <div>
      <h1 tabindex="-1">{{ t('recipeServer') }}</h1>
      <p>{{ t('rsIntro') }}</p>
    </div>
    <NcButton :disabled="busy" @click="load">{{ t('rsReload') }}</NcButton>
  </header>
  <NcNoteCard v-if="error" type="error" role="alert">{{ errorMessage(error) }}</NcNoteCard>
  <p v-if="notice" role="status" class="rs-notice">{{ notice }}</p>
  <NcLoadingIcon v-if="busy && !link" :aria-label="t('loading')" />
  <template v-if="link">
    <p class="muted">
      {{ t('rsService') }}: <span class="rs-service">{{ link.service }}</span>
    </p>

    <section class="rs-section" :aria-labelledby="'rs-share'">
      <h2 id="rs-share">{{ t('rsShare') }}</h2>
      <p v-if="!link.writer" class="muted">{{ t('rsReadOnly') }}</p>
      <template v-else-if="preview">
        <p class="muted">{{ t('rsShareHelp') }}</p>
        <article class="rs-card" :lang="preview.content.language">
          <h3>{{ preview.content.title }}</h3>
          <p v-if="preview.content.servings" class="muted" :lang="locale">
            {{ t('rsServings') }}: {{ preview.content.servings }}
          </p>
          <h4 :lang="locale">{{ t('rsIngredients') }}</h4>
          <ul>
            <li v-for="(line, index) in preview.content.ingredients" :key="index">
              {{ lineText(line) }}
            </li>
          </ul>
          <h4 :lang="locale">{{ t('rsSteps') }}</h4>
          <ol v-if="preview.content.steps?.length">
            <li v-for="(step, index) in preview.content.steps" :key="index">
              <strong v-if="step.section">{{ step.section }}: </strong>{{ step.text }}
            </li>
          </ol>
          <p v-else class="muted" :lang="locale">{{ t('rsNoSteps') }}</p>
        </article>
        <NcNoteCard v-if="preview.submission" type="info">{{ t('rsAlreadyUploaded') }}</NcNoteCard>
        <NcNoteCard v-else-if="!preview.upload_ready" type="warning">{{
          t('rsNeedsToken')
        }}</NcNoteCard>
        <form v-else class="rs-form" @submit.prevent="share">
          <NcCheckboxRadioSwitch v-model="dedicated" :disabled="busy">{{
            t('rsDedicate')
          }}</NcCheckboxRadioSwitch>
          <div class="actions">
            <NcButton type="submit" variant="primary" :disabled="busy || !dedicated">{{
              t('rsUpload')
            }}</NcButton><NcButton :to="`/h/${home}/recipes/${wanted?.recipe}`">{{
              t('cancel')
            }}</NcButton>
          </div>
        </form>
      </template>
      <template v-else>
        <p>{{ t('rsChoose') }}</p>
        <NcNoteCard v-if="!link.upload_ready" type="warning">{{ t('rsNeedsToken') }}</NcNoteCard>
        <NcButton :to="`/h/${home}/recipes`">{{ t('rsToRecipes') }}</NcButton>
      </template>
    </section>

    <section class="rs-section" aria-labelledby="rs-uploads">
      <h2 id="rs-uploads">{{ t('rsUploads') }}</h2>
      <NcNoteCard v-if="uploads && link.upload_ready && !uploads.reachable" type="warning">{{
        t('rsUnreachable')
      }}</NcNoteCard>
      <NcEmptyContent v-if="uploads && !uploads.uploads.length" :name="t('rsUploadsEmpty')" />
      <ul class="rs-list">
        <li v-for="entry in uploads?.uploads" :key="`${entry.recipe_id}-${entry.revision}`">
          <div class="rs-row">
            <div>
              <RouterLink
                :to="{
                  path: `/h/${home}/recipes/${entry.recipe_id}`,
                  query: { revision: entry.revision },
                }"
                ><strong>{{ entry.title }}</strong></RouterLink
              >
              <span class="rs-status" :data-status="entry.state?.status ?? 'unknown'">{{
                !entry.submission
                  ? t('rsStatusPending')
                  : entry.state?.status
                    ? t(statusLabel[entry.state.status])
                    : t('rsStatusUnknown')
              }}</span>
              <small v-if="entry.state?.received_at" class="muted">{{
                stamp(entry.state.received_at)
              }}</small>
            </div>
            <div class="actions">
              <NcButton
                v-if="!entry.submission && link.writer"
                :to="{ query: { recipe: entry.recipe_id, revision: entry.revision } }"
                >{{ t('rsRetry') }}</NcButton><NcButton
                v-if="entry.submission"
                :disabled="busy"
                :aria-expanded="!!checks[entry.submission]"
                @click="toggleChecks(entry.submission)"
                >{{ t(checks[entry.submission] ? 'rsHideChecks' : 'rsShowChecks') }}</NcButton
              ><NcButton
                v-if="entry.submission && link.owner && link.moderation_ready"
                :disabled="busy"
                @click="open(entry.submission)"
                >{{ t('rsModerate') }}</NcButton
              >
            </div>
          </div>
          <p v-if="entry.state?.reason">{{ t('rsReason') }}: {{ entry.state.reason }}</p>
          <p v-if="entry.state?.withdrawal_reason">
            {{ t('rsReason') }}: {{ entry.state.withdrawal_reason }}
          </p>
          <p v-if="entry.state?.published && entry.state.status === 'accepted'" class="muted">
            {{ t('rsPublishedAs') }}: {{ entry.state.published }}
          </p>
          <div v-if="entry.submission && checks[entry.submission]" class="rs-card">
            <h3>{{ t('rsChecks') }}</h3>
            <p v-if="!openFindings(checks[entry.submission]).length">
              {{ t('rsChecksSettled') }}
            </p>
            <template v-else>
              <p>{{ t('rsChecksOpen') }}</p>
              <ul lang="en">
                <li v-for="(finding, index) in openFindings(checks[entry.submission])" :key="index">
                  <template v-if="finding.line"
                    ><span :lang="locale">{{ t('rsLine') }}</span> {{ finding.line }}: </template
                  >{{ finding.message }}
                </li>
              </ul>
              <p class="muted">{{ t('rsChecksNote') }}</p>
            </template>
          </div>
        </li>
      </ul>
    </section>

    <section v-if="link.owner" class="rs-section" aria-labelledby="rs-moderation">
      <h2 id="rs-moderation">{{ t('rsModeration') }}</h2>
      <p v-if="!link.moderation_ready" class="muted">{{ t('rsModerationNeedsToken') }}</p>
      <template v-else>
        <p class="muted">{{ t('rsModerationHelp') }}</p>
        <p v-if="stats" class="muted">
          {{ stats.recipes }} {{ t('rsStatsRecipes') }} · {{ stats.open_lines }}
          {{ t('rsStatsOf') }} {{ stats.lines }} {{ t('rsStatsLines') }}
        </p>
        <h3>
          {{ t('rsQueue') }}<template v-if="queue"> ({{ queue.pending }})</template>
        </h3>
        <NcEmptyContent v-if="queue && !queue.submissions.length" :name="t('rsQueueEmpty')" />
        <ul class="rs-list">
          <li v-for="entry in queue?.submissions" :key="entry.id">
            <div class="rs-row">
              <div>
                <strong>{{ entry.title ?? entry.id }}</strong>
                <span class="rs-status" data-status="received">{{
                  t(entry.kind === 'recipe' ? 'rsKindRecipe' : 'rsKindIngredient')
                }}</span>
                <small class="muted"
                  >{{ stamp(entry.received_at)
                  }}<template v-if="entry.open_findings">
                    · {{ entry.open_findings }} {{ t('rsOpenFindings') }}</template
                  ><template v-if="entry.revises">
                    · {{ t('rsRevises') }} {{ entry.revises }}</template
                  ></small
                >
              </div>
              <NcButton :disabled="busy" @click="open(entry.id)">{{ t('rsReview') }}</NcButton>
            </div>
          </li>
        </ul>
        <p v-if="queue?.next" class="muted">{{ t('rsQueueMore') }}</p>

        <article v-if="current" class="rs-card rs-case" aria-labelledby="rs-case">
          <div class="rs-row">
            <h3 id="rs-case" :lang="current.content.language">
              {{ current.content.title ?? current.content.name ?? current.id }}
            </h3>
            <NcButton @click="current = undefined">{{ t('rsCloseCase') }}</NcButton>
          </div>
          <p>
            <span class="rs-status" :data-status="current.status ?? 'received'">{{
              t(statusLabel[current.status ?? 'received'])
            }}</span>
            <small class="muted">{{ stamp(current.received_at) }}</small>
          </p>
          <h4>{{ t('rsUploadedContent') }}</h4>
          <div :lang="current.content.language">
            <p v-if="current.content.servings" :lang="locale">
              {{ t('rsServings') }}: {{ current.content.servings }}
            </p>
            <ul>
              <li v-for="(line, index) in current.content.ingredients" :key="index">
                {{ lineText(line) }}
              </li>
            </ul>
            <ol>
              <li v-for="(step, index) in current.content.steps" :key="index">
                <strong v-if="step.section">{{ step.section }}: </strong>{{ step.text }}
              </li>
            </ol>
          </div>
          <p v-if="current.content.source_url">
            {{ t('rsSource') }}:
            <a
              :href="current.content.source_url"
              target="_blank"
              rel="noopener noreferrer nofollow"
              >{{ current.content.source_url }}</a
            >
          </p>
          <p v-if="current.content.tags?.length">
            {{ t('rsDeclaredTags') }}: {{ current.content.tags.join(', ') }}
          </p>
          <template v-if="current.report?.lines.length">
            <h4>{{ t('rsReadLines') }}</h4>
            <ul>
              <li v-for="line in current.report.lines" :key="line.line">
                {{ line.line }}. {{ line.text }} —
                <template v-if="line.ingredient.status === 'matched'"
                  >{{ t('rsMatched') }} ({{ line.ingredient.id }})</template
                ><template v-else>{{ t('rsNotMatched') }}</template
                ><template v-if="line.grams"> · {{ line.grams }} g</template>
              </li>
            </ul>
          </template>
          <p v-if="current.report?.nutrition">
            {{ t('rsNutrition') }}:
            {{
              t(
                current.report.nutrition.status === 'complete'
                  ? 'rsNutritionComplete'
                  : 'rsNutritionIncomplete',
              )
            }}
          </p>
          <template v-if="openFindings(current.report).length">
            <h4>{{ t('rsChecksOpen') }}</h4>
            <ul lang="en">
              <li v-for="(finding, index) in openFindings(current.report)" :key="index">
                <template v-if="finding.line"
                  ><span :lang="locale">{{ t('rsLine') }}</span> {{ finding.line }}: </template
                >{{ finding.message }}
              </li>
            </ul>
            <p class="muted">{{ t('rsChecksNote') }}</p>
          </template>
          <p v-else>{{ t('rsChecksSettled') }}</p>
          <template v-if="current.model_checks.length">
            <h4>{{ t('rsSuggestions') }}</h4>
            <div v-for="check in current.model_checks" :key="check.stage">
              <p class="muted">
                {{ check.stage }}<template v-if="check.model"> · {{ check.model }}</template>
              </p>
              <p v-if="!check.suggestions.length">{{ t('rsNoSuggestions') }}</p>
              <ul>
                <li v-for="(suggestion, index) in check.suggestions" :key="index">
                  {{ t('rsLine') }} {{ suggestion.line }}: {{ suggestion.amount }}
                  {{ suggestion.unit }} {{ suggestion.ingredient_id }}
                </li>
              </ul>
            </div>
          </template>

          <p v-if="current.decision">
            {{ t('rsDecision') }}:
            {{
              t(
                current.decision.decision === 'accept'
                  ? 'rsStatusAccepted'
                  : current.decision.decision === 'reject'
                    ? 'rsStatusRejected'
                    : 'rsStatusReturned',
              )
            }}
            · {{ current.decision.reviewer
            }}<template v-if="current.decision.reason"> · {{ current.decision.reason }}</template>
          </p>
          <p v-if="current.published" class="muted">
            {{ t('rsPublishedAs') }}: {{ current.published }}
          </p>
          <form v-if="!decided || live" class="rs-form" @submit.prevent>
            <LabeledField v-model="reviewer" :label="t('rsReviewer')" maxlength="100" />
            <p class="muted">{{ t('rsReviewerHelp') }}</p>
            <label class="field"
              >{{ t('rsReason') }}
              <textarea v-model="reason" rows="3" maxlength="2000"></textarea>
            </label>
            <p class="muted">{{ t(decided ? 'rsWithdrawHelp' : 'rsReasonHelp') }}</p>
            <div v-if="!decided" class="actions">
              <NcButton
                variant="primary"
                :disabled="busy || !reviewer.trim()"
                @click="settle('accept')"
                >{{ t('rsAccept') }}</NcButton><NcButton
                :disabled="busy || !reviewer.trim() || !reason.trim()"
                @click="settle('return')"
                >{{ t('rsReturn') }}</NcButton
              ><NcButton
                variant="error"
                :disabled="busy || !reviewer.trim() || !reason.trim()"
                @click="settle('reject')"
                >{{ t('rsReject') }}</NcButton
              >
            </div>
            <div v-else class="actions">
              <NcButton
                variant="error"
                :disabled="busy || !reviewer.trim() || !reason.trim()"
                @click="takeBack"
                >{{ t('rsWithdraw') }}</NcButton
              >
            </div>
            <template v-if="!decided && current.kind === 'recipe'">
              <p class="muted">{{ t('rsModelHelp') }}</p>
              <div class="actions">
                <NcButton :disabled="busy || !reviewer.trim()" @click="model('micro')">{{
                  t('rsAskMicro')
                }}</NcButton><NcButton
                  :disabled="busy || !reviewer.trim()"
                  @click="model('frontier')"
                  >{{ t('rsAskFrontier') }}</NcButton
                >
              </div>
            </template>
          </form>
        </article>
      </template>
    </section>

    <section class="rs-section" aria-labelledby="rs-connection">
      <h2 id="rs-connection">{{ t('rsConnection') }}</h2>
      <p v-if="!link.owner" class="muted">{{ t('rsOwnerOnly') }}</p>
      <form v-else class="rs-form" autocomplete="off" @submit.prevent="saveTokens">
        <p class="muted">{{ t('rsConnectionHelp') }}</p>
        <p class="muted">{{ t('rsOneToken') }}</p>
        <div class="rs-token">
          <LabeledField
            v-model="uploadToken"
            type="password"
            autocomplete="off"
            :label="`${t('rsUploadToken')} (${t(link.upload_ready ? 'rsTokenStored' : 'rsTokenMissing')})`"
            :placeholder="link.upload_ready ? t('rsTokenPlaceholder') : ''"
          /><NcButton
            v-if="link.upload_ready"
            :disabled="busy"
            :aria-label="`${t('rsRemoveToken')}: ${t('rsUploadToken')}`"
            @click="removeToken('upload_token')"
            >{{ t('rsRemoveToken') }}</NcButton
          >
        </div>
        <div class="rs-token">
          <LabeledField
            v-model="moderatorToken"
            type="password"
            autocomplete="off"
            :label="`${t('rsModeratorToken')} (${t(link.moderation_ready ? 'rsTokenStored' : 'rsTokenMissing')})`"
            :placeholder="link.moderation_ready ? t('rsTokenPlaceholder') : ''"
          /><NcButton
            v-if="link.moderation_ready"
            :disabled="busy"
            :aria-label="`${t('rsRemoveToken')}: ${t('rsModeratorToken')}`"
            @click="removeToken('moderator_token')"
            >{{ t('rsRemoveToken') }}</NcButton
          >
        </div>
        <NcButton
          type="submit"
          variant="primary"
          :disabled="busy || (!uploadToken && !moderatorToken)"
          >{{ t('rsSaveTokens') }}</NcButton
        >
      </form>
    </section>
  </template>
</template>
