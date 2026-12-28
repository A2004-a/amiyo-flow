use amiyo_flow_lib::ai::heuristic_cleanup;

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(said, want)| {
            let got = heuristic_cleanup(said);
            (got != *want).then(|| format!("  said: {said}\n  want: {want}\n  got:  {got}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {} wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// BUG-106: Whisper often splits a correction into several short sentences.
#[test]
fn a_corrected_value_replaces_the_first_one() {
    check(&[
        ("Can you reserve a table on Thursday? No, no. Wait, I mean on Friday.", "Can you reserve a table on Friday?"),
        ("Can you reserve seats for the concert on Thursday? No, no wait. I mean Friday.", "Can you reserve seats for the concert on Friday?"),
        ("Let's meet on Thursday, no, Friday.", "Let's meet on Friday."),
        ("Let's meet on Thursday. No, wait. Friday.", "Let's meet on Friday."),
        ("Let's meet Thursday, I mean Friday.", "Let's meet Friday."),
        ("Let's meet next Thursday morning, sorry, I meant Friday.", "Let's meet next Friday morning."),
        ("Remind me on Thursday, actually, tomorrow.", "Remind me tomorrow."),
        ("Remind me tomorrow, no wait, on Monday.", "Remind me on Monday."),
        ("The call is at five, I mean six.", "The call is at six."),
        ("We need five servers, no wait, six.", "We need six servers."),
        ("Order two pizzas for the team. No, no, three pizzas.", "Order three pizzas for the team."),
        ("The deadline is in June, sorry, July.", "The deadline is in July."),
        ("Book a table on Thursday, no wait, Friday, and invite Sam.", "Book a table on Friday, and invite Sam."),
        ("Book it on Thursday. No, wait, I mean on Friday for two people. Thanks for your help.", "Book it on Friday for two people. Thanks for your help."),
        ("I finished the report. Book it on Thursday, I mean Friday.", "I finished the report. Book it on Friday."),
    ]);
}

#[test]
fn a_corrected_name_or_phrase_replaces_the_first_one() {
    check(&[
        ("Send the file to Sam, I mean Tom.", "Send the file to Tom."),
        ("Send the file to Sam tomorrow. No, wait, I mean to Tom.", "Send the file to Tom tomorrow."),
        ("I want the red one, no wait, the blue one.", "I want the blue one."),
        ("Can you open the door? No, wait, the window?", "Can you open the window?"),
        ("Call Nina, sorry, call Mira.", "Call Mira."),
        ("Call Nina. Sorry, call Mira.", "Call Mira."),
        ("Send the file to my boss, I mean to my assistant.", "Send the file to my assistant."),
        ("Buy the black shoes, know the brown shoes.", "Buy the brown shoes."),
        // Said to someone, or something new
        ("I called Nina. Sorry, call me later.", "I called Nina. Sorry, call me later."),
        ("He talks to my son, I mean to my son and his friends.", "He talks to my son, I mean to my son and his friends."),
        ("Read the first page, know the last page number.", "Read the first page, know the last page number."),
    ]);
}

#[test]
fn spoken_file_names_sites_and_quotes() {
    check(&[
        ("Please fix the bug in main dot py and then run the tests.", "Please fix the bug in main.py and then run the tests."),
        ("Open the dot env file and add the API key.", "Open the .env file and add the API key."),
        ("The website is example dot com slash pricing.", "The website is example.com/pricing."),
        ("He said quote I will be there unquote and left.", "He said \"I will be there\" and left."),
        ("Look at google dot com.", "Look at google.com."), // not the address look@google.com
        ("There is a red dot in the corner.", "There is a red dot in the corner."),
        ("Can you give me a quote for the work?", "Can you give me a quote for the work?"),
        ("My email is sam at example dot com.", "My email is sam@example.com."),
    ]);
}

#[test]
fn ordinary_sentences_are_not_corrections() {
    let same = [
        "Is it on Thursday? No, it is on Friday.",
        "Is it five? No, six.",
        "He is smart, I mean really smart.",
        "I met Sam on Monday. I mean what I say.",
        "I can't meet Sam today. Sorry, John.",
        "We have five people. Six of them are new.",
        "They said no, wait for Friday.",
        "Please wait until Friday.",
        "It is on Friday, not Thursday.",
        "The shop opens on Monday. No, I have not been there.",
        "Come on Monday or Tuesday.",
    ];
    check(&same.map(|s| (s, s)));
}

/// Written after the rules, so the rules are not simply fitted to the lists above.
#[test]
fn unseen_corrections_and_unseen_ordinary_sentences() {
    check(&[
        ("Set an alarm for seven. No, no, eight.", "Set an alarm for eight."),
        ("Set an alarm for 7 am, no wait, 8 am.", "Set an alarm for 8 am."),
        ("Can we talk on Monday? Sorry, I mean Tuesday.", "Can we talk on Tuesday?"),
        ("Can we talk on Monday? Oh no, wait, Tuesday.", "Can we talk on Tuesday?"),
        ("Move the meeting to Wednesday, wait, no, Thursday at three.", "Move the meeting to Thursday at three."),
        ("My flight is on Saturday evening, I mean Sunday evening.", "My flight is on Sunday evening."),
        ("Please call Rahul. No, no, wait, I mean Priya.", "Please call Priya."),
        ("Email Priya about the invoice, I mean Rahul.", "Email Rahul about the invoice."),
        ("Buy ten apples, sorry, twelve apples.", "Buy twelve apples."),
        ("I will come tomorrow. Oops, I meant on Friday.", "I will come on Friday."),
        ("The meeting is on Friday morning. No, Saturday morning.", "The meeting is on Saturday morning."),
        ("The meeting is on Friday morning no, Saturday morning.", "The meeting is on Saturday morning."),
        ("Turn the volume up. No, down.", "Turn the volume down."),
        ("Make the background blue. No, no, green.", "Make the background green."),
        ("Send it to him, I mean her.", "Send it to her."),
        ("Create a new folder called projects, no, called clients.", "Create a new folder called clients."),
        ("Schedule the call for Monday at 4 p.m. No, wait. Tuesday at 5 p.m.", "Schedule the call for Tuesday at 5 p.m."),
        ("Can you plan the team call at 10 p.m.? No, no wait, 7 p.m.", "Can you plan the team call at 7 p.m.?"),
        ("Can we meet at five? No, no. I mean at six.", "Can we meet at six?"),
        ("Fix the bug in main dot py", "Fix the bug in main.py."),
        ("Can we meet at 5 p.m.? No, no, 6. Bring the files.", "Can we meet at 6 p.m.? Bring the files."),
        ("Book it for 4 pm, no, 5.", "Book it for 5 pm."),
        ("I need to buy a red shirt, sorry, a blue shirt.", "I need to buy a blue shirt."),
        ("Let's go to the cinema. No, no, let's go to the park.", "Let's go to the park."),
        ("Write an email to Priya, no wait, a message to Priya.", "Write a message to Priya."),
        ("I can't come on Thursday, I mean Friday.", "I can't come on Friday."),
        ("My birthday is on March 5th. No, wait, March 6th.", "My birthday is on March 6th."),
        ("I ordered two coffees and three teas. No, wait, four teas.", "I ordered two coffees and four teas."),
        ("We open in September. Wait, no. October.", "We open in October."),
        ("book a ticket on thursday no no wait i mean on friday", "Book a ticket on Friday."),
        ("book a ticket on thursday no wait friday", "Book a ticket on Friday."),
    ]);
    let same = [
        "I don't mean Monday, I mean Tuesday.",
        "I didn't say five, I mean six.",
        "It is not on Monday, I mean Tuesday.",
        "Wait for me on Friday, I mean it.",
        "I'm not going on Monday, I'm going on Tuesday.",
        "Is the shop open on Sunday? No, it is closed.",
        "No, no, no, that is wrong.",
        "Wait, I need to check the calendar first.",
        "Do you want tea? No, I want coffee.",
        "The train leaves at five. Wait for me on platform two.",
        "Sorry, the shop is closed on Sunday.",
        "I said Monday, but Tuesday is fine.",
        "Make it blue.",
        "I have two cats. No, two dogs would be too many.",
        "Do you leave on Monday? No, Tuesday.",
        "I met Priya on Monday and Rahul on Tuesday.",
        "Did Sam call? No, Priya called.",
        "Please make that two copies.",
        "There is no train on Sunday.",
        "I have no idea what you mean on Friday.",
        "By Friday I mean the end of the week.",
        "What do you mean?",
    ];
    check(&same.map(|s| (s, s)));
}
