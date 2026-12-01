import { describe, expect, it } from 'vitest'
import { parseFunding } from './funding.mjs'

describe('parseFunding', () => {
  it('ignores the untouched GitHub template', () => {
    const template = `# These are supported funding model platforms

github: # Replace with up to 4 GitHub Sponsors-enabled usernames e.g., [user1, user2]
patreon: # Replace with a single Patreon username
open_collective: # Replace with a single Open Collective username
ko_fi: # Replace with a single Ko-fi username
custom: # Replace with up to 4 custom sponsorship URLs e.g., ['link1', 'link2']
`
    expect(parseFunding(template)).toEqual([])
  })

  it('builds links in file order', () => {
    expect(parseFunding('ko_fi: wiseguy\ngithub: [Mr-Wiseguy, "other"]\npatreon: "someone"\n')).toEqual([
      { kind: 'ko_fi', url: 'https://ko-fi.com/wiseguy' },
      { kind: 'github', url: 'https://github.com/sponsors/Mr-Wiseguy' },
      { kind: 'github', url: 'https://github.com/sponsors/other' },
      { kind: 'patreon', url: 'https://www.patreon.com/someone' },
    ])
  })

  it('reads dash lists and custom URLs', () => {
    const text = `github:
  - alice
custom:
  - https://paypal.me/alice # tip jar
  - 'www.example.org/donate'
  - http://insecure.example.com
  - javascript:alert(1)
  - not a url
`
    expect(parseFunding(text)).toEqual([
      { kind: 'github', url: 'https://github.com/sponsors/alice' },
      { kind: 'custom', url: 'https://paypal.me/alice' },
      { kind: 'custom', url: 'https://www.example.org/donate' },
    ])
  })

  it('rejects odd usernames and unknown services', () => {
    expect(parseFunding('github: ../evil\npatreon: a b\nunknown_service: x\nko_fi: <script>\n')).toEqual([])
  })

  it('handles CRLF, BOM and duplicates', () => {
    expect(parseFunding('﻿github: bob\r\ncustom: ["https://bob.dev", "https://BOB.dev"]\r\n')).toEqual([
      { kind: 'github', url: 'https://github.com/sponsors/bob' },
      { kind: 'custom', url: 'https://bob.dev/' },
    ])
  })
})
