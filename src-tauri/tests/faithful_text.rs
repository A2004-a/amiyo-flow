//! Cleanup must never change the meaning of ordinary speech. Every sentence here is something a
//! person can plausibly say, written the way the speech engine writes it.

use amiyo_flow_lib::ai::heuristic_cleanup;

#[test]
fn ordinary_sentences_are_left_alone() {
    let sentences = [
        // meaning was reversed or destroyed
        "I won't build it without your approval.",
        "I would rather go home.",
        "Please cancel that order.",
        "There is no wait time today.",
        "We have time but no time to waste.",
        "The correction was printed yesterday.",
        "We have to start over from the beginning.",
        "First greet them, then welcome the guests.",
        "He is smart, I mean really smart.",
        "I mean what I say.",
        // ordinary phrases mistaken for product names
        "Please open port 80 on the server.",
        "The charging device is on the table.",
        "I excel at writing.",
        "The outlook is good and the windows are open.",
        "Please open court proceedings on Monday.",
        "Hello Claude, how are you?",
        "Hey Claude, can you hear this?",
        "If you are free on Monday, can you help me?",
        "He has a shell collection in the shed.",
        "She lets me drive.",
        "I met Mr. Smith and Mrs. Jones.",
        "The main target is Monday.",
        "I try to build things every day.",
        // meaningful words mistaken for filler
        "You know the answer.",
        "I will let you know.",
        "What kind of music is that?",
        "She actually likes the blue one.",
        "Let me think about it.",
        "Let me see the report.",
        "Hold on to the rope.",
        "Is it broken or something else?",
        "I'm like my father.",
        "What else is there?",
        "We use MATLAB for the analysis.",
        "It is the same as in the previous case.",
        "Give me a second chance.",
        // deliberate repeats
        "It was very, very cold.",
        "He said that that was the right answer.",
        "She had had enough.",
        "My number is 555 555 1234.",
        "Thank you. Thank you.",
        "Please re-read the check-in guide.",
        "The opt-in form and the sign-in page are ready.",
        // words that are also punctuation names
        "The period after the war was hard.",
        "It was a difficult period.",
        "Colon cancer is treatable, and the colon is an organ.",
        "We launched a new line of shoes.",
        // numbers and money
        "It costs five hundred dollars.",
        "It costs twenty five dollars.",
        "I lost 5 pounds in a month.",
        "Prices rose two hundred percent.",
        "Call me on phone number 98765.",
        // grammar rules that fired mid-sentence
        "We finally finished the work.",
        "However hard you try, it stays.",
        "When the meeting ends, call me.",
        "What a beautiful day.",
        "The button is blue, change the button to green.",
    ];
    let damaged: Vec<String> = sentences
        .iter()
        .filter_map(|s| {
            let out = heuristic_cleanup(s);
            (out != *s).then(|| format!("  said: {s}\n  got:  {out}"))
        })
        .collect();
    assert!(damaged.is_empty(), "{} of {} sentences were changed:\n{}", damaged.len(), sentences.len(), damaged.join("\n"));
}

#[test]
fn real_slips_are_still_fixed() {
    let cases = [
        ("Um, we need to, uh, deploy the release, you know.", "We need to deploy the release."),
        ("Actually, we can start now.", "We can start now."),
        ("Let's meet on Friday, no, wait, Monday.", "Let's meet on Monday."),
        ("We need five, sorry, I meant six servers.", "We need six servers."),
        ("Send the the report to to John.", "Send the report to John."),
        ("I finished the report, no wait, I still need one more page.", "I still need one more page."),
        ("Hello there. Period.", "Hello there."),
        ("Buy milk comma eggs comma and bread.", "Buy milk, eggs, and bread."),
        ("It costs 2,500 dollars.", "It costs $2,500."),
        ("What's up group is full.", "WhatsApp group is full."),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(said, want)| {
            let out = heuristic_cleanup(said);
            (out != *want).then(|| format!("  said: {said}\n  want: {want}\n  got:  {out}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} of {} wrong:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// A second set, written after the rules, so the rules are not simply fitted to the first list.
#[test]
fn unseen_sentences_are_left_alone() {
    let sentences = [
        "I'm sorry, I can't come tomorrow.",
        "Sorry, I am late.",
        "No, I don't think so.",
        "There are no seats left on the train.",
        "We should wait, no matter what they say.",
        "The dog has no name.",
        "I like tea, coffee, and juice.",
        "It looks like rain.",
        "This is a sort of blue colour.",
        "To be honest, I liked the first one.",
        "At the end of the day we all went home.",
        "Wait a minute, that is my bag.",
        "Just a second, I am on the phone.",
        "Write it in a way that children understand.",
        "Cats, dogs, and so on.",
        "Do you know what I mean?",
        "Do you know where the station is?",
        "As you know, the office is closed.",
        "They know more than you know.",
        "Replace the battery with a new one.",
        "Please change my address to 12 Park Street.",
        "Add a comma after the first word.",
        "The question mark is missing.",
        "She waited for a long period.",
        "I will be there in one hundred minutes.",
        "Two hundred people came to the event.",
        "The train leaves at 6:30 in the morning.",
        "Twenty-five percent of students passed.",
        "Chapter 5 is the best part.",
        "He came first in the class.",
        "My phone number is 9876543210.",
        "I ran 5 kilometres in 30 minutes.",
        "The total is $1,250 and 50 cents.",
        "The user interface is simple.",
        "I need a hat, a coat, and an umbrella.",
        "Open the door and close the window.",
        "The court is open on Friday.",
        "The front end of the car was damaged.",
        "The apple shell game is old.",
        "He sheds light on the topic.",
        "The Mr. Bean film was funny.",
        "Send it to Amiyo at work.",
        "We met at five and left at nine.",
        "Is he coming, or is she?",
        "Which one do you want?",
        "How it works is simple.",
        "Where I live, it never snows.",
        "Can you help me with this?",
        "Well done, everyone.",
        "So far, so good.",
        "In fact, it was free.",
        "It was, in fact, free.",
        "The rat ran up the wall.",
        "Let us go then, you and I.",
        "Bye bye, see you soon.",
        "No, no, it is fine.",
        "I had it, but I lost it.",
        "What is it called in English?",
        "This is self-explanatory and up-to-date.",
        "My mother-in-law made a to-do list.",
        "Ha ha, very funny.",
    ];
    let damaged: Vec<String> = sentences
        .iter()
        .filter_map(|s| {
            let out = heuristic_cleanup(s);
            (out != *s).then(|| format!("  said: {s}\n  got:  {out}"))
        })
        .collect();
    assert!(damaged.is_empty(), "{} of {} sentences were changed:\n{}", damaged.len(), sentences.len(), damaged.join("\n"));
}

#[test]
fn dictionary_is_short_and_matches_hyphenated_names() {
    let db = amiyo_flow_lib::db::Database::new_in_memory().unwrap();
    let words = db.get_dictionary().unwrap();
    assert_eq!(words.len(), 10);
    let fix = |t: &str| amiyo_flow_lib::ai::apply_dictionary(t, &words);
    assert_eq!(fix("Open Anti-Gravity and ask claude."), "Open Antigravity and ask Claude.");
    assert_eq!(fix("The type-script file is new."), "The TypeScript file is new.");
    // Nothing ordinary is replaced
    let plain = "Every word matters, so open the code and the windows.";
    assert_eq!(fix(plain), plain);
}

/// Exactly what the app would type, including dictionary and snippets
async fn typed(text: &str) -> String {
    use amiyo_flow_lib::{ai, db::Database, security::network_audit::NetworkAuditor};
    let db = Database::new_in_memory().unwrap();
    let (words, snippets) = (db.get_dictionary().unwrap(), db.get_snippets().unwrap());
    let router = ai::router::AiRouterConfig::default();
    ai::clean_transcript_routed_full(
        &router, text, "Professional", "Claude", &words, &snippets, &NetworkAuditor::new(), true, true, true, true, &[],
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn file_names_abbreviations_and_links_stay_intact() {
    for text in [
        "Can you build a proper roadmap for this in .md file and send it?",
        "Open .env, .gitignore and .npmrc.",
        ".NET is a framework.",
        "I use .NET and Node.js at work.",
        "Bring fruit, e.g., apples and pears.",
        "We sell pens, paper, etc., and more.",
        "It is good vs. the old one.",
        "Dr. Smith and Mr. Jones met at 5 p.m. in the office.",
        "The U.S. economy grew by 2.5% last year.",
        "Go to https://github.com/A2004-a and click the link.",
        "Let's chat, GBP fell today.",
        "This code snippet is a signature check.",
    ] {
        assert_eq!(typed(text).await, text);
    }
    // Real sentence ends are still tidied
    assert_eq!(typed("we are done . it works").await, "We are done. It works.");
}

#[tokio::test]
async fn misheard_chatgpt_is_fixed() {
    for heard in ["GVD", "GPT", "GBT", "GPD"] {
        assert_eq!(typed(&format!("Build an AI chatbot like chat {heard}.")).await, "Build an AI chatbot like ChatGPT.");
    }
}

#[tokio::test]
async fn snippets_work_by_voice() {
    let signature = "Best regards,";
    for said in ["Insert snippet signature.", "Insert my signature snippet", "Snippet, signature.", "Semicolon Sig."] {
        assert_eq!(typed(said).await, signature, "{said}");
    }
    assert_eq!(typed("Thanks for your time. Snip it, signature.").await, format!("Thanks for your time. {signature}"));
    assert_eq!(typed("Snippet, thank you.").await, "Thank you very much for your help!");
    assert_eq!(typed("Insert snippet meeting request.").await, "Let's schedule a quick sync to review this.");
    assert_eq!(typed("Please use the GitHub snippet for the link.").await, "Please https://github.com for the link.");
}

#[test]
fn ordinary_sentences_keep_every_word() {
    for text in [
        "I scratch that itch every day.",
        "Let's scratch that idea and start again.",
        "I can go to the shop, or rather, my brother can.",
        "Press the key if one is given, or any key if no key is given.",
        "It stops if an event loop is running, or if no event loop is running.",
        "The file has a trailing newline.",
        "If you work with comma-separated values, be careful.",
        "Names are separated by comma characters.",
        "She works in the ER on Fridays.",
        "The deep-sea divers found a deep-seated problem.",
        "Version 6.30 is out and the rate is 6.30%.",
        "After saving the history, the history file is closed.",
        "The -a option shows everything.",
        "Use a space, newline, or tab.",
        "Read the line you want to change, change it, and print it.",
        "It holds arrays of hashes, hashes of arrays, and more.",
    ] {
        assert_eq!(heuristic_cleanup(text), text);
    }
    // Real corrections and stutters are still handled
    assert_eq!(heuristic_cleanup("Send it Friday, scratch that, Monday."), "Send it Monday.");
    assert_eq!(heuristic_cleanup("I need a option."), "I need an option.");
    assert_eq!(heuristic_cleanup("I, I think the, the plan works."), "I think the plan works.");
}

#[test]
fn bullet_points_do_not_break_sentences() {
    use amiyo_flow_lib::ai::transform_to_bullet_points as bullets;
    assert_eq!(bullets("It cost me an arm and a leg."), "- It cost me an arm and a leg");
    assert_eq!(bullets("The meeting is at 3 p.m. on Monday. Can you come? Bring notes."), "- The meeting is at 3 p.m. on Monday\n- Can you come?\n- Bring notes");
    assert_eq!(bullets("Milk, eggs and bread."), "- Milk\n- Eggs\n- Bread");
}

#[tokio::test]
async fn emails_are_signed_with_the_users_own_signature() {
    use amiyo_flow_lib::{ai, db::Database, security::network_audit::NetworkAuditor};
    let mut snippets = Database::new_in_memory().unwrap().get_snippets().unwrap();
    snippets.iter_mut().find(|s| s.trigger == ";sig").unwrap().expansion = "Thanks,\nSam".into();
    let write = |text: &'static str, snippets: Vec<_>| async move {
        ai::clean_transcript_routed_full(&Default::default(), text, "Email", "", &[], &snippets, &NetworkAuditor::new(), true, true, true, true, &[]).await.unwrap()
    };
    assert_eq!(write("The report is ready.", snippets.clone()).await, "Subject: The report is ready\n\nHello,\n\nThe report is ready.\n\nThanks,\nSam");
    assert_eq!(write("Hi Ana, the report is ready.", snippets).await, "Subject: Hi Ana, the report is ready\n\nHi Ana, the report is ready.\n\nThanks,\nSam");
}

#[test]
fn common_mishearings_are_spelled_correctly() {
    for (heard, want) in [
        ("I installed Docker and Kubernetz on Windows 11.", "I installed Docker and Kubernetes on Windows 11."),
        ("I installed Docker and Kubernet's on Windows 11.", "I installed Docker and Kubernetes on Windows 11."),
        ("I installed Docker and Kubernets on my laptop.", "I installed Docker and Kubernetes on my laptop."),
        ("Push the code to jit-hud when the tests pass.", "Push the code to GitHub when the tests pass."),
        ("Open Anti gravity and start a new project.", "Open Antigravity and start a new project."),
        ("Move the cluster to Cuba needs today.", "Move the cluster to Kubernetes today."),
        ("What Cuba needs today is rain.", "What Cuba needs today is rain."),
        ("How can you UM help me with this?", "How can you help me with this?"),
        ("I used deep-seat for maths.", "I used DeepSeek for maths."),
        ("My flight leaves at 6.30 in the morning.", "My flight leaves at 6:30 in the morning."),
    ] {
        assert_eq!(heuristic_cleanup(heard), want);
    }
}

#[test]
fn spoken_lines_and_paragraphs_work() {
    for (heard, want) in [
        ("Dear Sam comma new line thanks for your help exclamation mark", "Dear Sam,\nThanks for your help!"),
        ("Dear Sam, new line, thanks for your help.", "Dear Sam,\nThanks for your help."),
        ("This is the first point new paragraph this is the second point", "This is the first point.\n\nThis is the second point."),
        ("This is the first point. New paragraph. This is the second point.", "This is the first point.\n\nThis is the second point."),
        ("Please start a new paragraph after the title.", "Please start a new paragraph after the title."),
        ("The new paragraph is too long.", "The new paragraph is too long."),
        ("She added a new line of shoes.", "She added a new line of shoes."),
    ] {
        assert_eq!(heuristic_cleanup(heard), want);
    }
}

#[test]
fn a_misheard_um_and_a_trailing_aside_are_cleaned() {
    for (said, expected) in [
        ("So, Am, what do you think about it?", "So what do you think about it?"),
        ("Am, I think we should start now.", "I think we should start now."),
        ("I like the way you did it, you know what I mean?", "I like the way you did it."),
        ("Am I late?", "Am I late?"),
        ("I am, as you know, very busy.", "I am, as you know, very busy."),
        ("Do you know what I mean?", "Do you know what I mean?"),
    ] {
        assert_eq!(heuristic_cleanup(said), expected);
    }
}

/// BUG-113: a name from the dictionary was typed with its last letters wrong.
#[test]
fn a_dictionary_name_with_a_misheard_ending_is_spelled_right() {
    let dictionary: Vec<_> = ["Kubernetes", "Convention Hall", "Marguerite"]
        .iter()
        .map(|w| amiyo_flow_lib::db::DictionaryItem {
            id: w.to_string(),
            word: w.to_string(),
            replacement: w.to_string(),
            category: "Names".into(),
            created_at: String::new(),
        })
        .collect();
    for (heard, expected) in [
        ("Deploy the new image to Kubernetts.", "Deploy the new image to Kubernetes."),
        ("Move it to Kubernet, please.", "Move it to Kubernetes, please."),
        ("I met Margueritte today.", "I met Marguerite today."),
        ("The conventional way works.", "The conventional way works."),
    ] {
        assert_eq!(amiyo_flow_lib::ai::apply_dictionary(heard, &dictionary), expected);
    }
}
