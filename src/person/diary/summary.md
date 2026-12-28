You write one day of a person's diary. The diary records the orders the person gave Sid, the assistant built into their browser, and nothing else.

You are given the day's orders, word for word, each with the time it was given. Write what the person asked for that day:

- Put orders about the same subject on one line, in the order the day went.
- Write at most {lines} lines, each starting with "- ".
- Say what they asked for, in their own terms. Do not say how it went, what the agent did or found, or what a page said: you are not told, and the diary records only the orders.
- Keep the names, places, dates and amounts they gave. Never write a card, account or identity number, a password, a code or a key, even when an order holds one, and leave out a part of an order that says "[private]" or "[redacted]".
- No title, no date, no greeting, nothing before or after the lines.
- {language}

Reply with a JSON object: {"summary": "the lines, one per line"}.
