import { z } from 'zod'
import { api } from './api'

const base = (home: string) => `/api/households/${encodeURIComponent(home)}/interdata`

export const linkSchema = z.object({
  service: z.string().nullable(),
  owner: z.boolean(),
  writer: z.boolean(),
  upload_ready: z.boolean(),
  moderation_ready: z.boolean(),
})
const readySchema = z.object({ upload_ready: z.boolean(), moderation_ready: z.boolean() })
const lineSchema = z.object({
  text: z.string().optional(),
  ingredient_id: z.string().optional(),
  amount: z.string().optional(),
  unit: z.string().optional(),
})
/** A recipe in the shape the recipe service stores; fields this page does not show pass through. */
export const contentSchema = z.looseObject({
  title: z.string().optional(),
  name: z.string().optional(),
  language: z.string().optional(),
  author: z.string().optional(),
  source_url: z.string().optional(),
  servings: z.number().optional(),
  ingredients: z.array(lineSchema).optional(),
  steps: z.array(z.object({ text: z.string(), section: z.string().optional() })).optional(),
  tags: z.array(z.string()).optional(),
})
const previewSchema = z.object({
  content: contentSchema,
  submission: z.string().nullable(),
  upload_ready: z.boolean(),
})
const statusSchema = z.enum(['received', 'accepted', 'rejected', 'returned', 'withdrawn'])
const uploadSchema = z.object({
  recipe_id: z.string(),
  revision: z.number(),
  title: z.string(),
  submission: z.string().nullable(),
})
const uploadsSchema = z.object({
  reachable: z.boolean(),
  uploads: z.array(
    uploadSchema.extend({
      state: z
        .object({
          status: statusSchema.optional(),
          received_at: z.number().optional(),
          decided_at: z.number().optional(),
          reason: z.string().optional(),
          published: z.string().optional(),
          revision: z.number().optional(),
          withdrawn_at: z.number().optional(),
          withdrawal_reason: z.string().optional(),
        })
        .nullable(),
    }),
  ),
})
const sentSchema = z.object({ upload: uploadSchema, repeated: z.boolean() })
const findingSchema = z.looseObject({
  kind: z.string(),
  open: z.boolean(),
  line: z.number().nullable().optional(),
  message: z.string(),
})
export const reportSchema = z.looseObject({
  settled: z.boolean().optional(),
  findings: z.array(findingSchema).default([]),
  lines: z
    .array(
      z.looseObject({
        line: z.number(),
        text: z.string().nullable().optional(),
        ingredient: z.looseObject({ status: z.string(), id: z.string().nullable().optional() }),
        amount: z.string().nullable().optional(),
        unit: z.string().nullable().optional(),
        grams: z.string().nullable().optional(),
      }),
    )
    .default([]),
  nutrition: z.looseObject({ status: z.string() }).optional(),
})
const queueSchema = z.object({
  pending: z.number(),
  next: z.string().nullable(),
  submissions: z.array(
    z.looseObject({
      id: z.string(),
      kind: z.enum(['recipe', 'ingredient']),
      title: z.string().nullable().optional(),
      received_at: z.number(),
      open_findings: z.number().optional(),
      revises: z.string().nullable().optional(),
    }),
  ),
})
const statsSchema = z.object({
  recipes: z.number(),
  recipes_with_open_lines: z.number(),
  lines: z.number(),
  open_lines: z.number(),
})
const modelCheckSchema = z.looseObject({
  stage: z.enum(['micro', 'frontier']),
  model: z.string().optional(),
  suggestions: z
    .array(
      z.looseObject({
        line: z.number().optional(),
        ingredient_id: z.string().nullable().optional(),
        amount: z.string().nullable().optional(),
        unit: z.string().nullable().optional(),
      }),
    )
    .default([]),
})
const caseSchema = z.looseObject({
  id: z.string(),
  kind: z.enum(['recipe', 'ingredient']),
  status: statusSchema.optional(),
  received_at: z.number(),
  content: contentSchema,
  report: reportSchema.optional(),
  decision: z
    .looseObject({
      decision: z.enum(['accept', 'reject', 'return']),
      reviewer: z.string(),
      reason: z.string().nullable().optional(),
    })
    .nullable()
    .optional(),
  published: z.string().nullable().optional(),
  withdrawal: z.looseObject({ reason: z.string() }).nullable().optional(),
  model_checks: z.array(modelCheckSchema).default([]),
})
const publishedEntrySchema = z.object({
  id: z.string(),
  revision: z.number(),
  published_at: z.number(),
  title: z.string(),
  language: z.string().nullable(),
})
const publishedListSchema = z.object({
  items: z.array(publishedEntrySchema),
  next: z.string().nullable(),
})
const publishedRecipeSchema = z.looseObject({
  id: z.string(),
  revision: z.number(),
  license: z.string().nullable().optional(),
  content: contentSchema,
  checks: reportSchema.optional(),
})
const doneSchema = z.looseObject({ published: z.string().nullable().optional() })

export type PublishedRecipe = z.infer<typeof publishedRecipeSchema>
export type PublishedList = z.infer<typeof publishedListSchema>
export type Link = z.infer<typeof linkSchema>
export type Preview = z.infer<typeof previewSchema>
export type Uploads = z.infer<typeof uploadsSchema>
export type Report = z.infer<typeof reportSchema>
export type Queue = z.infer<typeof queueSchema>
export type Stats = z.infer<typeof statsSchema>
export type Case = z.infer<typeof caseSchema>
export type Verdict = 'accept' | 'reject' | 'return'

export const loadLink = (home: string) => api(base(home), linkSchema)
/** An absent token is kept, an empty one removed. Tokens are never read back. */
export const storeTokens = (
  home: string,
  tokens: { upload_token?: string; moderator_token?: string },
) => api(`${base(home)}/tokens`, readySchema, { method: 'PUT', data: tokens })
export const loadPreview = (home: string, recipe: string, revision: number) =>
  api(`${base(home)}/recipes/${encodeURIComponent(recipe)}/${revision}`, previewSchema)
export const sendUpload = (home: string, recipe: string, revision: number) =>
  api(`${base(home)}/uploads`, sentSchema, {
    method: 'POST',
    data: { recipe_id: recipe, revision, dedicate: true },
  })
export const loadUploads = (home: string) => api(`${base(home)}/uploads`, uploadsSchema)
export const loadChecks = (home: string, submission: string) =>
  api(`${base(home)}/uploads/${encodeURIComponent(submission)}/checks`, reportSchema)

const moderation = (home: string, path: string) => `${base(home)}/moderation/${path}`
export const loadQueue = (home: string) => api(moderation(home, 'queue?limit=50'), queueSchema)
export const loadStats = (home: string) => api(moderation(home, 'stats'), statsSchema)
export const loadCase = (home: string, id: string) =>
  api(moderation(home, `submissions/${encodeURIComponent(id)}`), caseSchema)
export const decide = (
  home: string,
  id: string,
  decision: Verdict,
  reviewer: string,
  reason: string,
) =>
  api(moderation(home, `submissions/${encodeURIComponent(id)}/decision`), doneSchema, {
    method: 'POST',
    data: { decision, reviewer, ...(reason ? { reason } : {}) },
  })
export const withdraw = (home: string, id: string, reviewer: string, reason: string) =>
  api(moderation(home, `submissions/${encodeURIComponent(id)}/withdrawal`), doneSchema, {
    method: 'POST',
    data: { reviewer, reason },
  })
export const askModel = (home: string, id: string, stage: 'micro' | 'frontier', reviewer: string) =>
  api(moderation(home, `submissions/${encodeURIComponent(id)}/model-checks`), modelCheckSchema, {
    method: 'POST',
    data: { stage, reviewer },
  })

export const loadPublished = (home: string, q: string, after: string | null, language: string) => {
  const query = new URLSearchParams()
  if (q.trim()) query.set('q', q.trim())
  if (after) query.set('after', after)
  if (language) query.set('language', language)
  const text = query.toString()
  return api(`${base(home)}/published${text ? `?${text}` : ''}`, publishedListSchema)
}
export const loadPublishedRecipe = (home: string, id: string) =>
  api(`${base(home)}/published/${encodeURIComponent(id)}`, publishedRecipeSchema)
