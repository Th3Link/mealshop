import { locale, t } from './i18n'
export function duration(seconds: number): string {
  const value = Math.max(0, Math.floor(seconds)),
    days = Math.floor(value / 86400),
    hours = Math.floor((value % 86400) / 3600),
    minutes = Math.floor((value % 3600) / 60),
    rest = value % 60
  return `${days ? `${days} ${t('cookDaysShort')} ` : ''}${String(hours).padStart(2, '0')}:${String(minutes).padStart(2, '0')}:${String(rest).padStart(2, '0')}`
}
export function localDate(seconds: number, timezone: string): string {
  try {
    return new Intl.DateTimeFormat(locale.value, {
      timeZone: timezone,
      dateStyle: 'medium',
      timeStyle: 'short',
    }).format(new Date(seconds * 1000))
  } catch {
    return new Date(seconds * 1000).toISOString()
  }
}
export function localInput(seconds: number, timezone: string): string {
  const parts = new Intl.DateTimeFormat('en-CA', {
    timeZone: timezone,
    calendar: 'iso8601',
    numberingSystem: 'latn',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hourCycle: 'h23',
  }).formatToParts(new Date(seconds * 1000))
  const get = (type: Intl.DateTimeFormatPartTypes) =>
    parts.find((p) => p.type === type)?.value ?? ''
  return `${get('year')}-${get('month')}-${get('day')}T${get('hour')}:${get('minute')}:${get('second')}`
}
export function zone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone
}
/** Shows a local date-time such as 2026-12-01T21:14:03 in the reader's format, without seconds. */
export function localLabel(local: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(local)
  if (!m) return local
  const date = new Date(Date.UTC(+m[1]!, +m[2]! - 1, +m[3]!, +m[4]!, +m[5]!))
  try {
    return new Intl.DateTimeFormat(locale.value, {
      timeZone: 'UTC',
      dateStyle: 'medium',
      timeStyle: 'short',
    }).format(date)
  } catch {
    return `${m[1]}-${m[2]}-${m[3]} ${m[4]}:${m[5]}`
  }
}
/** The time zone is only worth showing when it differs from the reader's own. */
export function foreignZone(timezone: string): string {
  return timezone === zone() ? '' : timezone
}
