import type { EngineInterface, Register } from 'claude-code'

// TelegramAIHub leaves a message for a conversation in its own private folder as
// <session id>.<number>.json. The conversation takes it and submits it as the person's
// prompt, so it shows up right away and runs with that conversation's own settings.
// Nothing here uses the network, and an answer goes back through the Stop hook.

const FOLDER = '/Library/Application Support/TelegramAIHub/send'
const POLL_MS = 400
const STALE_MS = 10_000

const S = { dir: '', busy: false }

function note($: EngineInterface, err: unknown): void {
  $.ui.log(`telegram-ai-hub: ${err instanceof Error ? err.message : String(err)}`, { to: 'debug' })
}

async function take($: EngineInterface, name: string): Promise<void> {
  const base = `${S.dir}/${name.slice(0, -'.json'.length)}`
  // Whoever renames the file first has it: this conversation, or the app that gave up.
  try {
    await $.fs.rename(`${base}.json`, `${base}.taken`)
  } catch {
    return
  }
  const message = JSON.parse(String(await $.fs.read(`${base}.taken`)))
  await $.fs.remove(`${base}.taken`)
  if (typeof message.text !== 'string' || !(Date.now() - message.at < STALE_MS)) return
  // Resolves only once the conversation is idle, so do not hold up the next look.
  void $.prompt
    .submit({ text: message.text, asUser: true })
    .then(r => {
      if (r.drop) throw new Error('the prompt was refused')
    })
    .catch(async err => {
      note($, err)
      await $.fs.write(`${base}.failed`, '')
    })
}

async function tick($: EngineInterface): Promise<void> {
  if (S.busy) return
  S.busy = true
  try {
    // Without the folder the app is not there, and none is created for it.
    if (!(await $.fs.exists(S.dir))) return
    const names = (await $.fs.list(S.dir)).map(f => f.name)
    const id = await $.session.id()
    // Tells the app that this conversation listens.
    if (!names.includes(`${id}.open`)) await $.fs.write(`${S.dir}/${id}.open`, '')
    for (const name of names.sort()) {
      if (name.startsWith(`${id}.`) && name.endsWith('.json')) await take($, name)
    }
  } catch (err) {
    note($, err)
  } finally {
    S.busy = false
  }
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    const started = await next(e)
    // Runs started by the app itself get their message directly.
    if (await $.env.get('TELEGRAM_AI_HUB')) return started
    S.dir = `${(await $.env.get('HOME')) ?? ''}${FOLDER}`
    $.clock.every(POLL_MS, () => {
      void tick($)
    })
    return started
  })

  on('session.end', async ($, e, next) => {
    if (S.dir) await $.fs.remove(`${S.dir}/${e.sessionId}.open`).catch(() => undefined)
    return next(e)
  })
}
