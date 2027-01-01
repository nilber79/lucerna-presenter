---
title: Audience page
description: "The web page that phones open for questions and polls in Lucerna Presenter, and the two requests it uses."
---
With the [Questions and polls](ref-add-ons.html#questions-and-polls) add-on, Lucerna has a second web server on port 7383. It is apart from the rest, so that phones in the room never reach the addresses that run the show.

It needs no PIN. It runs while the add-on is on.

## GET /

The page people open on their phones.

## GET /now

What people can do at the moment, as `application/json`. The page asks for it every few seconds.

```json
{
  "title": "Sunday",
  "asks": true,
  "names": true,
  "poll": {
    "id": 4,
    "round": 0,
    "question": "Which hymn next?",
    "several": false,
    "answers": [
      { "at": 0, "text": "Amazing Grace" },
      { "at": 1, "text": "It Is Well" }
    ]
  },
  "language": "en",
  "longest": 280,
  "words": { "Send": "Send" }
}
```

| Field | Type | Meaning |
| --- | --- | --- |
| `title` | Text | The heading of the page |
| `asks` | True or false | Whether questions are taken |
| `names` | True or false | Whether the page asks for a name |
| `poll` | Object or `null` | The poll that is open for voting |
| `poll.id` | Number | The poll's number |
| `poll.round` | Number | Goes up when the votes are cleared, so that phones can vote again |
| `poll.question` | Text | What is asked |
| `poll.several` | True or false | Whether more than one answer can be picked |
| `poll.answers` | List | The answers. `at` is the number to send. |
| `language` | Text | The language of the page, `en` or `es` |
| `longest` | Number | The most letters in a question |
| `words` | Object | The page's own words in that language |

## POST /send

Sends a question or a vote, as JSON. The header `X-Lucerna` has to be there, with any value. Without it, the answer is `404`. This keeps other websites from sending things through someone's browser.

A question:

```
curl -X POST http://HOST:7383/send -H "X-Lucerna: 1" \
  -d '{"phone": "a1b2c3", "text": "Where is the nursery?", "by": "Kim"}'
```

A vote:

```
curl -X POST http://HOST:7383/send -H "X-Lucerna: 1" \
  -d '{"phone": "a1b2c3", "poll": 4, "picks": [0]}'
```

| Field | Needed | Meaning |
| --- | --- | --- |
| `phone` | Yes | A text that stays the same for one phone, up to 40 letters |
| `text` | For a question | The question, up to 280 letters |
| `by` | No | The person's name, up to 40 letters |
| `poll` | For a vote | The poll's number |
| `picks` | For a vote | The numbers of the answers. A new vote from the same phone replaces the earlier one. |

| Status | Body | Meaning |
| --- | --- | --- |
| `200` | `ok` | Taken |
| `400` | `Not understood` | The JSON can't be read, or something is missing |
| `403` | `closed` | Questions aren't taken now |
| `404` | `Not found` | No such address, or no `X-Lucerna` header |
| `429` | `wait` | This phone sent a question less than 8 seconds ago, or more than 30 came within a second |

A vote for a poll that isn't open gets `ok` too, and doesn't count.

Questions wait in **Present**, **Messages** until someone shows them. Lucerna keeps the newest 1,000.
