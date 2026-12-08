//! Emoji picker data and recent-emoji history for the launcher.
//!
//! The table is a compact curated list ordered by popularity: the front of
//! the table is what `:` alone shows after any recently used emoji. A
//! curated table is used instead of a crate so keyword search (`:fire`,
//! `:flame`) and the popular ordering stay under our control without adding
//! a dependency (the `emojis` crate's license also carries Unicode-3.0 on
//! top of MIT/Apache, outside the project's allowed set).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Most recently used emoji remembered; the oldest drop off beyond this.
#[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
const MAX_RECENT: usize = 24;

/// `(glyph, display name, space-separated search keywords)`, popular first.
const TABLE: &[(&str, &str, &str)] = &[
    // Popular front: what `:` alone shows on a fresh install.
    ("😂", "Face with tears of joy", "joy tears laugh laughing cry happy lol"),
    ("😍", "Smiling face with heart-eyes", "heart eyes love smiling face heart-eyes crush"),
    ("🔥", "Fire", "fire flame hot lit burn"),
    ("❤️", "Red heart", "red heart love"),
    ("👍", "Thumbs up", "thumbs up yes like agree good thumbsup"),
    ("🙏", "Folded hands", "folded hands pray please thank hope hands"),
    ("😊", "Smiling face with smiling eyes and rosy cheeks", "blush smile happy rosy cheeks smiling eyes"),
    ("🎉", "Party popper", "party popper celebration tada confetti party"),
    ("💯", "Hundred points", "hundred points 100 perfect score keep real hundred"),
    ("👀", "Eyes", "eyes look see watch stare eyes"),
    ("💖", "Sparkling heart", "sparkling heart love glitter pink heart"),
    ("✨", "Sparkles", "sparkles glitter shine magic stars sparkles"),
    ("👏", "Clapping hands", "clapping hands clap applaud bravo clap hands"),
    ("🙌", "Raising hands", "raising hands celebrate hooray hands up praise raising hands"),
    ("🤣", "Rolling on the floor laughing", "rofl rolling floor laughing lol joy rolling"),
    ("🥹", "Face holding back tears", "holding back tears emotional moved touched proud cry tears holding back tears"),
    ("😉", "Winking face", "wink winking face flirt wink"),
    ("💕", "Two hearts", "two hearts love hearts pink two hearts"),
    ("💪", "Flexed biceps", "flexed biceps strong muscle arm gym power flex biceps"),
    ("👌", "OK hand", "ok hand okay perfect fingers ok hand"),
    ("✌️", "Victory hand", "victory hand peace fingers victory peace"),
    ("🤞", "Crossed fingers", "crossed fingers luck hope wish crossed fingers"),
    ("🫶", "Heart hands", "heart hands love gesture heart hands"),
    ("🎁", "Wrapped gift", "wrapped gift present gift birthday box wrapped gift"),
    ("🏆", "Trophy", "trophy winner award champion cup prize trophy"),
    ("🚀", "Rocket", "rocket ship space launch startup rocket"),
    ("💡", "Light bulb", "light bulb idea lightbulb lamp think light bulb"),
    ("✅", "Check mark button", "check mark button check tick done yes ok check"),
    ("❌", "Cross mark", "cross mark x wrong no delete close cross"),
    ("⏰", "Alarm clock", "alarm clock time wake morning alarm clock"),
    ("🔔", "Bell", "bell notification ring alert reminder bell"),
    ("💤", "Zzz", "zzz sleep snore tired zzz"),
    ("⚡", "High voltage", "high voltage lightning bolt zap electric flash energy high voltage"),
    // Hearts.
    ("🧡", "Orange heart", "orange heart love orange heart fall pumpkin"),
    ("💛", "Yellow heart", "yellow heart love yellow heart sunshine friendship gold"),
    ("💚", "Green heart", "green heart love green heart envy eco money jealous lime nature"),
    ("💙", "Blue heart", "blue heart love blue heart ocean sky cold sad loyalty trust water"),
    ("💜", "Purple heart", "purple heart love purple heart royalty lavender luxe grape violet rich"),
    ("🖤", "Black heart", "black heart love dark black heart evil goth sad death widow"),
    ("🤍", "White heart", "white heart love pure white heart innocent wedding blank empty ghost"),
    ("🤎", "Brown heart", "brown heart love brown heart chocolate earth dirt skin"),
    ("💔", "Broken heart", "broken heart sad breakup heartbreak love lost mending heartache shattered healing"),
    ("💘", "Heart with arrow", "heart with arrow cupid arrow love valentine shot romance struck pierced"),
    ("💝", "Heart with ribbon", "heart with ribbon gift love valentine present ribbon wrapped bonus birthday romantic"),
    ("💗", "Growing heart", "growing heart love growing bigger excitement grows pink glowing affection increasing pulse important"),
    ("💓", "Beating heart", "beating heart love pulse heartbeat cardiogram ecg throb alive pounding rhythm medical excitement nervous"),
    ("💞", "Revolving hearts", "revolving hearts love hearts spinning orbiting around valentine romance couple swirling loop affection"),
    ("💟", "Heart decoration", "heart decoration love heart square valentine decorative purple square icon cute design"),
    ("❣️", "Heavy heart exclamation", "heavy heart exclamation heart exclamation love heart bang important emotion passionate"),
    ("♥️", "Heart suit", "heart suit cards love playing cards hearts suit valentine poker casino bridge sign symbol"),
    ("💌", "Love letter", "love letter mail love valentine letter romance envelope heart miss you poem sweetheart sealed stamp pen pal"),
    // Faces.
    ("😀", "Grinning face", "grinning smile happy grin face grinning face"),
    ("😃", "Smiling face with open mouth", "smiling open mouth happy smile face open mouth"),
    ("😄", "Smiling face with open mouth and smiling eyes", "smile laughing happy open mouth smiling eyes"),
    ("😁", "Beaming face with smiling eyes", "beaming grin smile eyes beams beaming"),
    ("😆", "Smiling face with open mouth and tightly-closed eyes", "laugh smile closed eyes tightly closed laughing"),
    ("😅", "Smiling face with open mouth and cold sweat", "nervous sweat grin cold sweat relief smile awkward"),
    ("🙂", "Slightly smiling face", "slightly smiling polite smile slight slightly smiling"),
    ("🙃", "Upside-down face", "upside down silly upside-down face upside down"),
    ("😇", "Smiling face with halo", "halo angel innocent smiling face halo good"),
    ("🥰", "Smiling face with hearts", "hearts smiling face love hearts adore smiling hearts"),
    ("🤩", "Star-struck", "star struck star-struck wow excited eyes star starstruck"),
    ("😘", "Face blowing a kiss", "blowing kiss love kiss face blowing kiss blown kiss"),
    ("😗", "Kissing face", "kissing face kiss whistle kissing"),
    ("😚", "Kissing face with closed eyes", "kissing closed eyes kiss kissing closed eyes"),
    ("😙", "Kissing face with smiling eyes", "kissing smiling eyes kiss kissing smiling eyes"),
    ("😋", "Face savouring food", "savouring food yum delicious tongue foodie savouring savoring"),
    ("😛", "Face with tongue", "tongue face playful tongue sticking tongue face tongue out"),
    ("😜", "Winking face with tongue", "winking tongue silly joke wink winking tongue"),
    ("🤪", "Zany face", "zany crazy silly wild face zany"),
    ("😝", "Squinting face with tongue", "squinting tongue face silly tongue squinting tongue"),
    ("🤑", "Money-mouth face", "money mouth rich cash dollar money-mouth money face"),
    ("🤗", "Hugging face", "hugging hug warm hugs embrace hugging face"),
    ("🫢", "Face with open eyes and hand over mouth", "open eyes hand over mouth surprise shy gasp face hand mouth"),
    ("🫣", "Peeking face", "peeking peek shy hide peeking face peeking eye"),
    ("🤭", "Face with hand over mouth", "hand over mouth giggle shy oops face hand over mouth"),
    ("🤫", "Shushing face", "shushing secret quiet shh hush shushing face shush"),
    ("🤔", "Thinking face", "thinking think hmm ponder face thinking face"),
    ("🤨", "Face with raised eyebrow", "raised eyebrow suspicious eyebrow one brow raised eyebrow face"),
    ("😐", "Neutral face", "neutral meh face expressionless blank neutral face"),
    ("😑", "Expressionless face", "expressionless blank face deadpan expressionless"),
    ("😶", "Face without mouth", "without mouth silence silent mute speechless mouthless face without mouth"),
    ("🙄", "Face with rolling eyes", "rolling eyes eye roll annoyed whatever face rolling eyes eye-roll"),
    ("😏", "Smirking face", "smirking smirk smug face smirking face smirk"),
    ("😌", "Relieved face", "relieved relief calm face relaxed relieved face"),
    ("😔", "Pensive face", "pensive sad thoughtful face downcast pensive face"),
    ("😪", "Sleepy face", "sleepy tired drowsy face sleep sleepy face"),
    ("😴", "Sleeping face", "sleeping sleep snore zzz bed face sleeping face"),
    ("🤤", "Drooling face", "drooling drool hungry desire face drooling face saliva"),
    ("😷", "Face with medical mask", "medical mask doctor sick mask face medical mask face"),
    ("🤒", "Face with thermometer", "thermometer fever sick ill face thermometer face"),
    ("🤕", "Face with head-bandage", "head bandage injured hurt sick face head-bandage bandaged head"),
    ("🤢", "Nauseated face", "nauseated nausea sick green face nauseous nauseated face"),
    ("🤮", "Face vomiting", "vomiting vomit puke sick face vomiting face throw up"),
    ("🤧", "Sneezing face", "sneezing sneeze allergy sick cold face sneezing face achoo"),
    ("🥵", "Hot face", "hot heat sweat fever face red hot face"),
    ("🥶", "Cold face", "cold freezing frozen ice blue face cold face chilly"),
    ("🥴", "Woozy face", "woozy drunk dizzy wobbly face woozy face"),
    ("😵", "Face with crossed-out eyes", "crossed out eyes dizzy dead faint knocked out face crossed-out eyes"),
    ("🤐", "Zipper-mouth face", "zipper mouth secret silent shut zipper-mouth zipped sealed zipper mouth face"),
    ("😨", "Fearful face", "fearful scared afraid frightened face fear fearful face"),
    ("😰", "Anxious face with sweat", "anxious nervous worried sweat face uneasy anxious sweat"),
    ("😱", "Face screaming in fear", "screaming fear horror scream scared face screaming in fear scream face munch painting"),
    ("😳", "Flushed face", "flushed embarrassed blush hot red face shy flushed face"),
    ("🤯", "Exploding head", "exploding head mind blown wow shocked head explosion exploding head"),
    ("🥺", "Pleading face", "pleading puppy beg please face eyes pleading face pleading eyes"),
    ("😟", "Worried face", "worried face anxious concerned brow worried face"),
    ("😕", "Confused face", "confused face puzzled unsure meh confused face confounded"),
    ("🙁", "Slightly frowning face", "slightly frowning sad frown face slightly frowning"),
    ("☹️", "Frowning face", "frowning sad face frown frowning face"),
    ("😦", "Frowning face with open mouth", "frowning open mouth sad worried face frowning open mouth"),
    ("😧", "Anguished face", "anguished pain agonized face distress anguished face"),
    ("😢", "Crying face", "crying cry tear sad face tears crying face tear drop"),
    ("😭", "Loudly crying face", "loudly crying sobbing bawl tears face cry loudly crying face sob"),
    ("😖", "Confounded face", "confounded frustrated squeezed eyes face defeated confounded face"),
    ("😣", "Persevering face", "persevering frustrated determined face struggle persevering face"),
    ("😩", "Tired face", "tired weary exhausted face sigh tired face"),
    ("🥱", "Yawning face", "yawning yawn tired bored face sleepy yawning face"),
    ("😤", "Face with steam from nose", "steam nose triumph exasperated huff face angry breath steam nose face"),
    ("😡", "Pouting face", "pouting angry mad red face rage pout pouting face"),
    ("😠", "Angry face", "angry mad annoyed face red angry face irritation"),
    ("🤬", "Face with symbols on mouth", "symbols mouth swearing cursing profanity angry face symbols on mouth @#$%"),
    ("😈", "Smiling face with horns", "horns devil smiling evil horns face smiling horns devil face"),
    ("👿", "Angry face with horns", "horns devil angry evil horns face angry horns devil face"),
    ("🤡", "Clown face", "clown circus makeup face clown face clown nose"),
    ("💩", "Pile of poo", "pile poo poop shit crap dung face pile of poo poo emoji smiling poo"),
    ("👻", "Ghost", "ghost boo spooky halloween face spirit ghost emoji"),
    ("💀", "Skull", "skull death dead bones face skull emoji"),
    ("☠️", "Skull and crossbones", "skull crossbones pirate death danger skull and crossbones poison"),
    ("👽", "Alien", "alien ufo extraterrestrial face space alien emoji"),
    ("👾", "Alien monster", "alien monster space invader game monster alien monster emoji pixel alien"),
    ("🤖", "Robot", "robot bot machine computer face android robot emoji"),
    ("🎃", "Jack-o'-lantern", "jack-o'-lantern pumpkin halloween lantern jack o lantern jack lantern"),
    ("😎", "Smiling face with sunglasses", "smiling sunglasses cool face sunglasses smug chill confident awesome boss summer shades"),
    ("🥳", "Partying face", "partying face celebrate party hat horn birthday bash festive confetti hooray new year graduation promotion success jubilation dance fiesta carnival party time cheers"),
    ("🫠", "Melting face", "melting face melt hot dissolve heat sarcasm embarrassment wilting disappearing summer melting"),
    ("🫡", "Saluting face", "saluting salute respect military yes sir honor greeting aye aye ready saluting"),
    ("🤠", "Cowboy hat face", "cowboy hat face yeehaw cowboy western texas howdy rodeo country"),
    ("🥸", "Disguised face", "disguised face incognito disguise fake mustache glasses nose sneaky hiding identity undercover secret agent clever prank costume anonymous tricky spy mystery"),
    ("🤥", "Lying face", "lying face liar pinocchio nose growing fib dishonest tall tale long nose wooden puppet mythomania stretches truth deceit fake news big fib story exaggeration lying"),
    ("🫥", "Dotted line face", "dotted line face invisible dotted outline depressed lonely fading away ghosted disappearing feelings numb hollow erased forgotten transparent emotions vaporized existential"),
    ("🫨", "Shaking face", "shaking face shake vibrate earthquake trembling nervous wobbling jelly rattled shiver cold anxiety buzzing seismic unstable jittery vibration phone ringing scared dizzy"),
    ("😵‍💫", "Face with spiral eyes", "face spiral eyes dizzy hypnotized swirly confused trippy overwhelmed woozy vertigo stars around head cartoon dizzy spellbound spiral eyes"),
    ("☺️", "Smiling face", "smiling face blush smile shy embarrassed rosy warm pleased content pleasant gentle modest happy smiling face"),
    // Hands and people.
    ("👋", "Waving hand", "waving hand wave hello hi bye hand wave goodbye greeting"),
    ("🤚", "Raised back of hand", "raised back hand raised backhand stop hand raised back of hand"),
    ("🖐️", "Hand with fingers splayed", "hand fingers splayed raised hand five hand splayed"),
    ("✋", "Raised hand", "raised hand hand stop high five palm raised hand"),
    ("🫳", "Palm down hand", "palm down hand dropping palm down hand"),
    ("🫴", "Palm up hand", "palm up hand offering palm up hand"),
    ("🤏", "Pinching hand", "pinching hand small tiny pinch fingers pinching pinch"),
    ("🤌", "Pinched fingers", "pinched fingers italian pinched hand fingers together pinched fingers emoji ma che vuoi"),
    ("🫰", "Hand with index finger and thumb crossed", "index thumb crossed heart finger heart money crossed fingers thumb hand crossed heart"),
    ("🤟", "Love-you gesture", "love you gesture ily hand rock love-you love you gesture i love you hand sign"),
    ("🤘", "Sign of the horns", "sign horns rock metal horns hand sign of the horns devil horns"),
    ("🤙", "Call me hand", "call me hand shaka hang loose phone hand call me hand sign surfer"),
    ("👈", "Backhand index pointing left", "pointing left backhand index left point backhand index pointing left"),
    ("👉", "Backhand index pointing right", "pointing right backhand index right point backhand index pointing right"),
    ("👆", "Backhand index pointing up", "pointing up backhand index up point backhand index pointing up point up"),
    ("👇", "Backhand index pointing down", "pointing down backhand index down point backhand index pointing down point down"),
    ("☝️", "Index pointing up", "index pointing up finger up one index pointing up point up number one"),
    ("🫵", "Index pointing at the viewer", "pointing at viewer you finger point you index pointing at viewer"),
    ("👎", "Thumbs down", "thumbs down dislike no down thumb thumbs down"),
    ("✊", "Raised fist", "raised fist fist power protest hand raised fist"),
    ("👊", "Oncoming fist", "oncoming fist punch fist bump hand oncoming fist"),
    ("👐", "Open hands", "open hands jazz hands hug hands open hands"),
    ("🤲", "Palms up together", "palms up together offering pray hands dua palms up together"),
    ("👶", "Baby", "baby infant child face baby"),
    ("👧", "Girl", "girl child young face girl"),
    ("👦", "Boy", "boy child young face boy"),
    ("🧒", "Child", "child kid person young child"),
    ("🧑", "Person", "person adult human neutral person"),
    ("👨", "Man", "man adult male person man"),
    ("👩", "Woman", "woman adult female person woman"),
    ("👮", "Police officer", "police officer cop policeman policewoman officer police"),
    ("🕵️", "Detective", "detective spy inspector sleuth detective"),
    ("👷", "Construction worker", "construction worker builder hard hat helmet construction worker"),
    ("🤴", "Prince", "prince royalty crown man prince"),
    ("👸", "Princess", "princess royalty crown woman princess"),
    ("🎅", "Santa Claus", "santa claus christmas father xmas beard santa"),
    ("🦸", "Superhero", "superhero hero cape powers superhero"),
    ("🦹", "Supervillain", "supervillain villain evil superhero nemesis supervillain"),
    ("🧙", "Mage", "mage wizard magic person mage wizard staff"),
    ("🧚", "Fairy", "fairy magic sparkle wings person fairy"),
    ("🧛", "Vampire", "vampire dracula fangs halloween person vampire"),
    ("🧟", "Zombie", "zombie undead walking dead person zombie"),
    ("💆", "Massage", "massage spa face relaxation person massage"),
    ("💇", "Haircut", "haircut salon person scissors hair haircut"),
    ("👁️", "Eye", "eye eyeball look see watching eye eye emoji"),
    ("👂", "Ear", "ear hear listening body ear ear emoji"),
    ("👃", "Nose", "nose smell body nose nose emoji"),
    ("👅", "Tongue", "tongue lick taste body tongue tongue emoji"),
    ("💋", "Kiss mark", "kiss mark lips lipstick love kiss kiss mark"),
    ("👄", "Mouth", "mouth lips talking mouth body mouth emoji"),
    // Animals and nature.
    ("🐶", "Dog face", "dog face dog puppy pet canine dog emoji"),
    ("🐱", "Cat face", "cat face cat kitty pet feline cat emoji"),
    ("🐭", "Mouse face", "mouse face mouse rodent animal mouse"),
    ("🐹", "Hamster", "hamster cute pet rodent animal face hamster"),
    ("🐰", "Rabbit face", "rabbit face bunny rabbit animal ears rabbit face bunny"),
    ("🦊", "Fox face", "fox face fox animal sly orange fox"),
    ("🐻", "Bear", "bear animal teddy bear face brown bear"),
    ("🐼", "Panda", "panda bear animal cute face china panda emoji"),
    ("🐨", "Koala", "koala bear animal australia cute koala"),
    ("🐯", "Tiger face", "tiger face tiger animal cat wild stripes tiger"),
    ("🦁", "Lion", "lion king animal face savanna mane lion"),
    ("🐮", "Cow face", "cow face cow moo animal farm face cow"),
    ("🐷", "Pig face", "pig face piggy animal pink farm oink pig"),
    ("🐸", "Frog", "frog animal amphibian green croak face frog emoji"),
    ("🐵", "Monkey face", "monkey face monkey animal primate see monkey face"),
    ("🙈", "See-no-evil monkey", "see no evil monkey cover eyes shy see-no-evil monkey three wise monkeys"),
    ("🙉", "Hear-no-evil monkey", "hear no evil monkey cover ears hear-no-evil monkey three wise monkeys"),
    ("🙊", "Speak-no-evil monkey", "speak no evil monkey cover mouth speak-no-evil monkey three wise monkeys"),
    ("🐙", "Octopus", "octopus sea animal tentacles ocean octopus emoji"),
    ("🦄", "Unicorn", "unicorn magical horse rainbow fantasy animal unicorn face"),
    ("🐝", "Honeybee", "honeybee bee insect honey wings buzz honeybee emoji"),
    ("🦋", "Butterfly", "butterfly insect pretty wings spring animal butterfly emoji"),
    ("🐢", "Turtle", "turtle tortoise animal shell slow reptile turtle emoji"),
    ("🐟", "Fish", "fish sea animal ocean swim fish emoji tropical fish fish face"),
    ("🐬", "Dolphin", "dolphin sea animal mammal flipper ocean jump dolphin emoji"),
    ("🦈", "Shark", "shark predator ocean animal jaws danger sea shark emoji great white"),
    ("🐳", "Spouting whale", "spouting whale whale ocean sea water spout whale spouting"),
    ("🌸", "Cherry blossom", "cherry blossom flower pink spring sakura bloom cherry blossom emoji"),
    ("🌹", "Rose", "rose flower red love romantic bloom rose emoji"),
    ("🌻", "Sunflower", "sunflower flower yellow summer bloom sun sunflower emoji"),
    ("🌷", "Tulip", "tulip flower spring bloom pink tulip emoji"),
    ("🌲", "Evergreen tree", "evergreen tree forest pine christmas tree evergreen tree"),
    ("🌳", "Deciduous tree", "deciduous tree green leafy tree summer deciduous tree"),
    ("🌴", "Palm tree", "palm tree tropical beach coconut tree island palm tree"),
    ("🌵", "Cactus", "cactus desert plant succulent spiky nature cactus emoji"),
    ("🍀", "Four leaf clover", "four leaf clover lucky clover luck irish green shamrock four leaf clover"),
    ("🍁", "Maple leaf", "maple leaf fall autumn canada leaf red maple leaf"),
    ("🍂", "Fallen leaf", "fallen leaf autumn fall leaf drifting fallen leaf"),
    ("🌿", "Herb", "herb leaf green plant nature cooking herb"),
    ("☘️", "Shamrock", "shamrock clover irish luck green plant shamrock emoji"),
    ("🌍", "Globe showing Europe-Africa", "globe earth world europe africa planet international globe europe africa world map"),
    ("🌎", "Globe showing Americas", "globe americas earth world planet globe americas north south america"),
    ("🌏", "Globe showing Asia-Australia", "globe asia australia earth world planet globe asia australia asia pacific"),
    ("🌙", "Crescent moon", "crescent moon night moon lunar crescent sky crescent moon emoji"),
    ("⭐", "Star", "star rating favorite glowing star white medium star star emoji"),
    ("🌟", "Glowing star", "glowing star starlight shine sparkle star glowing star emoji"),
    ("🌈", "Rainbow", "rainbow colors weather sky arc pride rainbow emoji rainbow flag colors"),
    ("☀️", "Sun", "sun sunny weather sunshine bright day sun sun emoji"),
    ("⛅", "Sun behind cloud", "sun behind cloud partly cloudy weather partly sunny sun cloud"),
    ("☁️", "Cloud", "cloud weather cloudy sky overcast cloud cloud emoji"),
    ("🌧️", "Cloud with rain", "cloud rain rainy weather storm rain cloud cloud with rain umbrella rain"),
    ("⛈️", "Cloud with lightning and rain", "cloud lightning rain thunderstorm storm weather thundercloud rain lightning storm"),
    ("❄️", "Snowflake", "snowflake snow winter cold frozen christmas snowflake emoji snowflake"),
    ("☃️", "Snowman", "snowman snow winter christmas snowman snowman emoji frosty"),
    ("🌊", "Water wave", "water wave ocean sea surf wave tsunami water wave emoji great wave kanagawa"),
    ("💧", "Droplet", "droplet drop water blue droplet liquid droplet emoji sweat drop"),
    ("🌋", "Volcano", "volcano eruption lava mountain island volcano emoji"),
    ("🏔️", "Snow-capped mountain", "snow capped mountain snow mountain peak alpine ski snow-capped mountain"),
    ("🏝️", "Desert island", "desert island tropical island palm beach island paradise desert island"),
    // Food and drink.
    ("🍎", "Red apple", "red apple apple fruit orchard teacher red red apple emoji"),
    ("🍏", "Green apple", "green apple apple fruit sour green apple green apple emoji"),
    ("🍌", "Banana", "banana fruit yellow peel monkey banana banana emoji"),
    ("🍓", "Strawberry", "strawberry berry fruit red sweet strawberry strawberry emoji"),
    ("🍇", "Grapes", "grapes grape fruit bunch vineyard purple grapes grapes emoji"),
    ("🍉", "Watermelon", "watermelon melon fruit summer slice watermelon watermelon emoji"),
    ("🍋", "Lemon", "lemon citrus fruit sour yellow lemon lemon emoji"),
    ("🍑", "Peach", "peach fruit fuzzy pink peach peach emoji butt peach emoji"),
    ("🍒", "Cherries", "cherries cherry fruit pair red cherries stem cherries emoji"),
    ("🥑", "Avocado", "avocado fruit green toast avocado healthy avocado emoji"),
    ("🌶️", "Hot pepper", "hot pepper chili pepper spicy hot pepper red hot pepper emoji chili"),
    ("🍕", "Pizza", "pizza slice cheese pizza italian food slice pizza emoji pepperoni pizza"),
    ("🍔", "Hamburger", "hamburger burger cheeseburger fast food burger bun hamburger emoji"),
    ("🍟", "French fries", "french fries fries potato fast food snack fries french fries emoji"),
    ("🌭", "Hot dog", "hot dog sausage bun dog food frankfurter hot dog emoji"),
    ("🍿", "Popcorn", "popcorn movie snack cinema popcorn bucket popcorn emoji"),
    ("☕", "Hot beverage", "hot beverage coffee tea cup hot drink cafe coffee hot beverage emoji steam cup coffee bean"),
    ("🍵", "Teacup without handle", "teacup tea green tea cup teacup matcha teacup without handle emoji"),
    ("🍺", "Beer mug", "beer mug beer alcohol lager cheers foam mug beer mug emoji beer"),
    ("🍷", "Wine glass", "wine glass wine alcohol grape winery red wine glass wine glass emoji merlot cabernet"),
    ("🥂", "Clinking glasses", "clinking glasses cheers toast champagne glasses celebrate clink clinking glasses emoji congrats"),
    ("🍰", "Shortcake", "shortcake cake strawberry dessert slice cake shortcake emoji strawberry cake slice"),
    ("🎂", "Birthday cake", "birthday cake cake birthday celebrate candle cake party birthday cake emoji"),
    ("🍩", "Doughnut", "doughnut donut doughnut sweet pastry ring donut pink donut doughnut emoji donut emoji homer simpson donut"),
    ("🍪", "Cookie", "cookie biscuit chocolate chip cookie snack cookie cookie emoji"),
    ("🍫", "Chocolate bar", "chocolate bar chocolate cocoa sweet bar candy chocolate chocolate bar emoji willy wonka"),
    ("🍬", "Candy", "candy sweet sugar wrapped candy treat candy emoji sweet wrapper candy corn candy"),
    ("🍭", "Lollipop", "lollipop candy sweet lollipop sucker rainbow swirl lollipop emoji"),
    ("🍯", "Honey pot", "honey pot honey bee sweet pot honey jar dipper honey pot emoji winnie the pooh honey"),
    ("🧀", "Cheese wedge", "cheese wedge cheese dairy yellow wedge mouse cheese cheese wedge emoji cheddar swiss cheese slice"),
    ("🍳", "Cooking", "cooking egg fried egg pan breakfast cooking fry cooking emoji sunny side up egg frying pan"),
    ("🥞", "Pancakes", "pancakes pancake breakfast stack syrup pancakes maple pancakes emoji flapjacks hotcakes stack of pancakes weekend brunch pancakes"),
    ("🍦", "Soft ice cream", "soft ice cream swirl cone ice cream dessert soft serve soft ice cream emoji mr whippy cone soft serve ice cream twin cone"),
    ("🍨", "Ice cream", "ice cream sundae dessert bowl ice cream scoop ice cream emoji bowl sundae glass dish ice cream"),
    ("🍧", "Shaved ice", "shaved ice snow cone dessert shaved ice kakigori shaved ice emoji rainbow snow cone slushie shaved ice dessert favourite summer treat snow cone"),
    // Activities, travel, objects, symbols, flags.
    ("⚽", "Soccer ball", "soccer ball football ball sport soccer goal soccer ball emoji world cup football"),
    ("🏀", "Basketball", "basketball ball hoop sport nba basketball orange basketball emoji three pointer dunk"),
    ("🏈", "American football", "american football football ball sport nfl pigskin american football emoji super bowl touchdown quarterback"),
    ("⚾", "Baseball", "baseball ball sport mlb baseball diamond hardball baseball emoji pitcher batter home run baseball ball"),
    ("🎾", "Tennis", "tennis ball racket sport tennis ball green tennis emoji tennis racket ball court wimbledon tennis ball"),
    ("🎱", "Pool 8 ball", "pool 8 ball billiard pool ball eight ball magic 8ball snooker pool 8 ball emoji black ball number 8 pool cue chalk"),
    ("🏓", "Ping pong", "ping pong table tennis paddle ball pong sport ping pong emoji table tennis bat ball table tennis paddle"),
    ("🏸", "Badminton", "badminton shuttlecock racket sport birdie badminton badminton emoji shuttle cock racquet badminton birdie"),
    ("🥊", "Boxing glove", "boxing glove boxing punch glove sport fighter ko boxing glove emoji red glove martial arts boxing match"),
    ("✈️", "Airplane", "airplane plane flight travel jet fly airport airplane emoji top view plane take off landing plane window view sky plane passport vacation holiday trip adventure journey airplane mode"),
    ("🚗", "Automobile", "automobile car red car drive automobile vehicle road trip automobile emoji family car sedan car automobile driving license test"),
    ("🚕", "Taxi", "taxi cab taxi car yellow taxi ride hail city cab taxi emoji taxi driver uber lyft cab taxi sign"),
    ("🚲", "Bicycle", "bicycle bike cycling ride bike bicycle wheels sport exercise commute bicycle emoji two wheels pedal bike ride cycling race tour de france mountain bike road bike"),
    ("🛴", "Kick scooter", "kick scooter scooter ride push scooter kick scooter emoji micromobility electric scooter share scooter lime bird kick scooter"),
    ("🚁", "Helicopter", "helicopter chopper rotor fly helicopter rescue helicopter emoji air ambulance helicopter ride helicopter tour helicopter view sky helicopter blade helicopter sky"),
    ("⛵", "Sailboat", "sailboat boat sailing yacht sea sailboat water marine sailboat emoji sail boat regatta yacht sailing boat cruise ship sailboat harbor marina voyage sailboat sunset"),
    ("🏠", "House", "house home building house real estate home sweet home cottage house emoji house with garden family home mortgage property house hunting new home houseplant house home"),
    ("🏢", "Office building", "office building building work office tower downtown skyscraper corporate office building emoji business headquarters city office skyscraper glass building office tower work from office"),
    ("🏫", "School", "school building education schoolhouse classroom learning building school emoji back to school elementary school university campus school building students teachers school yard"),
    ("🏥", "Hospital", "hospital medical building health doctor hospital cross emergency clinic hospital emoji medical center healthcare emergency room hospital building doctor nurse patient treatment surgery medicine pharmacy hospital sign"),
    ("⛽", "Fuel pump", "fuel pump gas station gasoline fuel petrol pump car fuel fuel pump emoji gas pump petrol station refuel fuel prices diesel unleaded fuel pump nozzle gas station"),
    ("🔑", "Key", "key keyhole lock password access key golden door unlock secret key key emoji house key car key encryption key private key key to success key lock keyhole door key master key skeleton key"),
    ("🗝️", "Old key", "old key antique key vintage skeleton key old key door old key emoji rusty key treasure chest key old fashioned key vintage key skeleton key door lock antique brass key golden old key"),
    ("📱", "Mobile phone", "mobile phone smartphone cell phone iphone mobile android phone call mobile phone emoji smartphone screen mobile device cellular telephone iphone x mobile phone with arrow iphone calling"),
    ("💻", "Laptop computer", "laptop computer notebook laptop pc code work laptop screen technology laptop computer emoji programmer developer coding laptop macbook laptop on desk computer science laptop keyboard remote work laptop job interview laptop"),
    ("⌚", "Watch", "watch smartwatch wrist watch time apple watch wearable clock watch watch emoji timepiece wristwatch smart watch fitness tracker watch face analog watch digital watch"),
    ("📸", "Camera with flash", "camera photo photography picture snap camera lens film camera with flash emoji flash photography camera flash camera icon photograph camera shutter camera lens aperture"),
    ("🔍", "Magnifying glass tilted right", "magnifying glass zoom search find magnify detective inspect lens magnifying glass tilted right magnifying glass emoji search icon detective zoom in magnifying glass"),
    ("📌", "Pushpin", "pushpin pin thumbtack tack pushpin memo note pin red pushpin pushpin emoji bulletin board pin map pin location tack pin note reminder pinned pin board cork board"),
    ("📎", "Paperclip", "paperclip paper clip attach office paperclip metal clip document attach paperclip emoji binder clip attachment office supplies stationary paperclip chain mail attach file paperclip"),
    ("✂️", "Scissors", "scissors cut snipping shears tailor scissors blade craft cut scissors emoji hair scissors cutting paper craft scissors safety scissors salon barber scissors"),
    ("✏️", "Pencil", "pencil write drawing pencil pencil yellow graphite write essay pencil lead pencil emoji writing instrument pencil sketch drawing pencil edit pencil icon pencil case wooden pencil mechanical pencil"),
    ("📚", "Books", "books book stack books reading library study books literature novel stacks books emoji stack of books library bookshelf reading books education books knowledge books pile of books"),
    ("📖", "Open book", "open book reading book read study open book bible book pages open book emoji reading book open pages bookworm storybook open book icon literature open book on table reading time"),
    ("🥇", "1st place medal", "1st place medal first place gold medal winner champion number one medal award 1st place medal emoji gold medalist olympics first place ribbon medal ceremony podium winner medal number one champion gold"),
    ("💰", "Money bag", "money bag dollar sack money rich money bag cash dollar bag wealth money bag emoji dollar sign bag money money bag with dollar sign savings investment fortune loot moneybag"),
    ("💳", "Credit card", "credit card payment card bank credit card plastic money checkout card credit card emoji debit card visa mastercard payment method credit card transaction online shopping card credit limit"),
    ("💸", "Money with wings", "money wings flying money dollar fly away money cash wings spend money with wings emoji money flying away spending money bills flying cash wings banknotes flying money wasted spendthrift money wings"),
    ("📈", "Chart increasing", "chart increasing graph growth chart stocks uptrend finance chart increasing trend rocket stocks chart increasing emoji stock market graph going up bullish investing profit chart trend line graph arrow up business growth sales chart statistics data chart increasing profits"),
    ("🎮", "Video game", "video game controller gaming gamepad controller video game play games console joystick video game emoji game controller xbox playstation nintendo controller retro gaming arcade gaming setup gamer esports video games"),
    ("🎲", "Game die", "game die dice die casino roll game dice cube random luck die game die emoji dice roll dice gambling dice game board game dice pair snakes and ladders dice throw dice probability dice"),
    ("🎯", "Bullseye", "bullseye target dart dartboard aim center target bullseye direct hit archery target bullseye emoji target dartboard striking target hit the target aiming goal objective bullseye target practice archery dartboard target icon marketing target audience"),
    ("🎨", "Artist palette", "artist palette art paint palette painter colors artist palette creative painting palette artist palette emoji paint palette watercolor palette art palette paint mixing colors artistic palette painting palette artist tools palette knife"),
    ("🎭", "Performing arts", "performing arts theater masks drama theatre masks performing arts stage acting comedy tragedy masks performing arts emoji theatre masks drama masks comedy tragedy theater stage play masks actor actress drama club performing arts center"),
    ("🎤", "Microphone", "microphone mic karaoke sing microphone stage mic singer voice microphone microphone emoji singing microphone podcast microphone recording studio microphone live microphone concert microphone karaoke night singer microphone"),
    ("🎧", "Headphones", "headphones music listening headphones audio dj headphones music earbuds headphones emoji over-ear headphones music podcast headphones listening to music headphones on head dj headphones studio headphones wireless headphones noise cancelling headphones beat headphones hifi audio"),
    ("🎸", "Guitar", "guitar music instrument rock guitar electric acoustic guitar chords band guitar music concert guitar emoji electric guitar acoustic guitar rock and roll guitar player guitar strings guitar hero guitar concert live music guitar solo guitar amplifier"),
    ("🎹", "Musical keyboard", "musical keyboard piano keyboard music keys piano instrument keyboard piano notes piano keyboard synthesizer musical keyboard emoji piano keyboard music composition piano lessons keyboard piano grand piano electronic keyboard piano keys play piano piano practice"),
    ("🎵", "Musical note", "musical note music note song melody tune musical note eighth note music notation beamed note musical note emoji music symbol eighth note quaver music note icon sing a song musical note sheet music"),
    ("🎶", "Musical notes", "musical notes music notes song singing melody notes tunes musical notes choir music notes performance musical notes emoji singing notes music festival musical notes floating musical notes dancing music musical notes concert musical notes"),
    ("🔮", "Crystal ball", "crystal ball fortune future magic crystal ball psychic prediction orb crystal ball wizard fortune teller crystal ball emoji fortune teller crystal ball future telling magic orb psychic reading crystal ball gaze crystal ball destiny crystal ball foresight crystal ball witchcraft crystal ball"),
    ("🧲", "Magnet", "magnet magnetic attraction physics horseshoe magnet magnetism science pull magnet red silver magnet emoji magnetic attraction horseshoe magnet fridge magnet magnet attraction opposite poles science experiment magnet strength magnetic field u-shaped magnet"),
    ("💣", "Bomb", "bomb boom explode explosive bomb weapon cartoon fuse bomb kaboom bomb emoji explosive dynamite bomb cartoon bomb tnt bomb fuse lit bomb explosion danger bomb defuse cartoon bomb comic bomb"),
    ("💥", "Collision", "collision boom explosion bang burst collision comic explosion impact starburst collide crash collision emoji comic explosion starburst pow bam slam crash bang explosion cartoon explosion"),
    ("👓", "Glasses", "glasses spectacles eyewear nerd glasses reading glasses hipster glasses vision spectacles eyeglasses glasses emoji nerd glasses smart glasses reading glasses glasses on face eyeglasses prescription glasses optician",),
    ("🕶️", "Sunglasses", "sunglasses shades cool dark glasses summer beach sunglasses aviator ray ban sunglasses sunglasses emoji cool shades sunglasses face sunny day sunglasses style sunglasses fashion beach sunglasses"),
    ("👕", "T-shirt", "t-shirt tshirt shirt clothes tee casual shirt clothing fashion t-shirt top wear t-shirt emoji plain t shirt clothes closet t shirt outfit casual wear t-shirt design cotton t shirt"),
    ("👟", "Running shoe", "running shoe sneaker shoe athletic footwear running shoe sneaker trainers sport shoe jogging shoe running shoe emoji sneakers athletic shoes running shoes jogging sneakers sport sneakers nike running shoes marathon running shoe training shoes shoes for running"),
    ("🎩", "Top hat", "top hat fancy magician formal hat top hat gentleman monocle top hat emoji magician hat formal wear top hat wedding top hat rich man top hat gentleman hat vintage top hat steampunk top hat monopoly man top hat"),
    ("🧢", "Billed cap", "billed cap baseball cap hat cap trucker hat billed cap snapback cap brim hat sport cap billed cap emoji baseball cap farmer cap trucker cap snapback hat dad hat sports cap"),
    ("⏳", "Hourglass not done", "hourglass not done waiting time sands running out hourglass flowing sand time passing sands of time hourglass not done deadline hourglass not done emoji sand timer waiting hour sands falling hourglass time management procrastination hurry time is running out"),
    ("⌛", "Hourglass done", "hourglass done time sand timer hourglass finished sands hourglass done complete time up hourglass done emoji sand timer finished hourglass time sands settled hourglass done deadline passed time expiration hourglass done waiting over"),
    ("📅", "Calendar", "calendar date schedule planner calendar month date appointment daily calendar page daily schedule cal calendar emoji monthly calendar desk calendar wall calendar calendar app planner diary agenda calendar reminder calendar date today schedule meeting"),
    ("🔕", "Bell with slash", "bell slash muted silent no bell notification off bell crossed do not disturb bell with slash quiet bell off notifications off mute bell bell with slash emoji muted bell silent mode do not disturb bell notifications disabled bell slash red bell off silent notifications"),
    ("🚫", "Prohibited", "prohibited no forbidden ban not allowed prohibited sign stop prohibited circle slash no entry prohibited red circle prohibited emoji no sign forbidden sign ban symbol do not enter prohibited area no smoking sign prohibited symbol restricted zone"),
    ("⛔", "No entry", "no entry sign do not enter stop prohibited no entry road sign red circle white bar no entry street sign wrong way no entry emoji do not enter sign no entry barrier street closed no entry traffic sign restricted access"),
    ("⚠️", "Warning", "warning alert caution danger warning sign yellow triangle exclamation warning hazard caution sign attention warning triangle warning emoji caution tape warning sign danger ahead warning triangle sign exclamation mark hazard warning construction warning"),
    ("♻️", "Recycling symbol", "recycling symbol recycle reuse green recycle arrows loop recycling environment recycling symbol green arrows earth recycling recycling emoji recycle symbol arrows circle sustainability recycling bin recycling program green recycling logo reduce reuse recycle"),
    ("♿", "Wheelchair symbol", "wheelchair symbol accessible disability handicap wheelchair accessible symbol blue wheelchair sign parking accessible wheelchair wheelchair symbol emoji disabled access wheelchair accessibility handicapped parking disability symbol wheelchair friendly accessible toilet wheelchair ramp"),
    ("🔞", "No one under eighteen", "no one under eighteen 18 adult only restricted age 18+ no under 18 eighteen symbol mature content age restriction 18 badge no one under eighteen emoji adult only sign age limit 18 plus only sign restricted adults only 18 rated mature audience only"),
    ("🆘", "SOS button", "sos button emergency help sos distress sos red button help rescue emergency signal sos sos button emoji emergency button sos sign distress signal rescue help sos morse code sos button phone emergency sos feature"),
    ("🆗", "OK button", "ok button okay ok sign okay button ok yes agree ok button blue ok ok button emoji okay sign ok button icon ok hand signal ok button blue background ok button agreement ok gesture ok button meaning ok button japanese ok button english"),
    ("⭕", "Hollow red circle", "hollow red circle o red circle target hollow circle red ring hunt target o button hollow red circle guessed letter wrong hollow red circle emoji red o circle target circle tic tac toe o red circle marker hollow circle red outline"),
    ("🔴", "Red circle", "red circle record button red dot circle red recording live red circle button record indicator red dot red circle emoji recording button red circle live indicator red dot notification red circle badge recording in progress red circle icon"),
    ("🔵", "Blue circle", "blue circle blue dot circle blue facebook messenger blue circle color dot blue ball blue circle emoji blue circle button fb messenger indicator blue dot blue circle icon blue sphere blue marble"),
    ("🟢", "Green circle", "green circle online indicator green dot circle green status online available green circle button signal green light go green circle emoji online status green dot whatsapp online green circle indicator available now green light signal"),
    ("🇺🇸", "Flag: United States", "flag united states america usa us stars stripes flag american flag united states country flag usa independence flag stars and stripes old glory flag of united states of america stars stripes banner american flag emoji national flag usa proud american flag flying stars stripes"),
    ("🇬🇧", "Flag: United Kingdom", "flag united kingdom britain uk england great britain union jack british flag london flag uk country britain flag england scotland wales flag united kingdom emoji union jack flag british national flag uk flag flying london england flag"),
    ("🇫🇷", "Flag: France", "flag france french paris eiffel flag france tricolor bleu blanc rouge france flag european country french flag liberty flag france emoji french tricolor flag france national flag paris france flag flying bleu blanc rouge french flag pride"),
    ("🇩🇪", "Flag: Germany", "flag germany german deutschland berlin flag germany black red gold flag german country oktoberfest flag germany european flag germany emoji german national flag deutschlandflagge black red yellow flag germany flag waving berlin germany"),
    ("🇯🇵", "Flag: Japan", "flag japan japanese tokyo flag japan rising sun red circle flag japanese country asia flag japan hinomaru flag flag japan emoji japanese flag rising sun flag japan national flag tokyo japan flag waving hinomaru flag red sun disc japan"),
    ("🇮🇳", "Flag: India", "flag india indian delhi flag india saffron white green chakra flag indian country cricket bollywood flag india flag india emoji indian national flag tiranga flag india waving indian flag pride new delhi india flag saffron white green ashoka chakra"),
    ("🇧🇷", "Flag: Brazil", "flag brazil brazilian rio flag brazil green yellow diamond flag brazilian country soccer carnival flag brazil samba flag flag brazil emoji brazilian flag verde amarelo flag of brazil rio de janeiro flag brazil national flag ordem e progresso flag brazil waving"),
    ("🇨🇦", "Flag: Canada", "flag canada canadian toronto flag canada red maple leaf flag canadian country hockey syrup flag canada north flag flag canada emoji canadian flag maple leaf flag canada national flag ottawa canada flag waving red white maple leaf"),
    ("🇦🇺", "Flag: Australia", "flag australia australian sydney flag australia southern cross union jack flag australian country kangaroo down under flag australia oceania flag australia emoji australian flag southern cross flag australia national flag canberra australia flag waving union jack stars"),
    ("🇮🇹", "Flag: Italy", "flag italy italian rome pasta flag italy green white red tricolor flag italian country pizza mafia flag italy europe flag italy emoji italian flag tricolore flag italy national flag rome italy flag waving green white red vertical stripes"),
    ("🇪🇸", "Flag: Spain", "flag spain spanish madrid flag spain red yellow coat arms flag spanish country flamenco bullfight flag spain europe flag spain emoji spanish flag rojigualda flag spain national flag madrid spain flag waving red yellow horizontal stripes coat of arms"),
    ("🇰🇷", "Flag: South Korea", "flag south korea korean seoul flag south korea taegeuk yin yang flag korean country kpop flag south korea asia kimchi flag flag south korea emoji korean flag taegeukgi flag south korea national flag seoul korea flag waving yin yang tai chi symbol"),
    ("🇨🇳", "Flag: China", "flag china chinese beijing flag china red stars flag chinese country great wall flag china asia dragon flag people republic china flag prc flag china emoji chinese flag five stars flag china national flag beijing china flag waving red flag gold stars"),
    ("🏳️‍🌈", "Rainbow flag", "rainbow flag pride lgbt gay pride flag lgbtq rainbow flag colors diversity equality pride flag rainbow community flag pride march flag rainbow flag emoji lgbt pride flag gay pride rainbow flag flying pride parade lgbtq pride flag rainbow colors equality flag"),
];

/// One emoji in search results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmojiHit {
    pub glyph: &'static str,
    pub name: &'static str,
    pub keywords: &'static str,
}

impl EmojiHit {
    /// `:fire:`-style shortcode derived from the name.
    pub fn shortcode(&self) -> String {
        slugify(self.name)
    }
}

fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_underscore = true; // trims leading separators
    for c in name.chars() {
        if c.is_alphanumeric() {
            for lower in c.to_lowercase() {
                out.push(lower);
            }
            last_underscore = false;
        } else if !last_underscore {
            out.push('_');
            last_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

fn normalize(query: &str) -> String {
    let cleaned: String = query
        .trim()
        .trim_start_matches(':')
        .trim_end_matches(':')
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .collect();
    cleaned
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

fn score(name: &str, keywords: &str, q: &str) -> Option<u32> {
    let name_norm = name
        .to_ascii_lowercase()
        .replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let slug_compact: String = slugify(name).replace('_', "");
    let q_compact: String = q.replace(' ', "");
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() == 1 {
        let word = words[0];
        if slug_compact == q_compact || name_norm == q {
            return Some(100);
        }
        if slug_compact.starts_with(&q_compact) {
            return Some(90);
        }
        if name_norm.starts_with(q) {
            return Some(85);
        }
        if keywords.split_whitespace().any(|k| k == word) {
            return Some(80);
        }
        if name_norm.split_whitespace().any(|w| w.starts_with(word)) {
            return Some(75);
        }
        if keywords.split_whitespace().any(|k| k.starts_with(word)) {
            return Some(65);
        }
        if name_norm.contains(q) {
            return Some(60);
        }
        if keywords.contains(q) {
            return Some(50);
        }
        return None;
    }
    if name_norm.contains(q) || slug_compact == q_compact {
        return Some(85);
    }
    if keywords.contains(q) {
        return Some(70);
    }
    let combined = format!("{name_norm} {keywords}");
    if words.iter().all(|w| combined.contains(w)) {
        return Some(55);
    }
    if words.iter().all(|w| {
        combined
            .split_whitespace()
            .any(|token| token.starts_with(w))
    }) {
        return Some(50);
    }
    None
}

/// Search emoji by name/keywords. An empty query returns recently used
/// emoji first (in the order given), then the popular front of the table.
pub fn search(query: &str, recent: &[String], limit: usize) -> Vec<EmojiHit> {
    if limit == 0 {
        return Vec::new();
    }
    let q = normalize(query);
    if q.is_empty() {
        let mut out: Vec<EmojiHit> = Vec::new();
        for glyph in recent {
            if let Some(hit) = by_glyph(glyph) {
                if !out.iter().any(|h| h.glyph == hit.glyph) {
                    out.push(hit);
                }
            }
            if out.len() >= limit {
                return out;
            }
        }
        for &(glyph, name, keywords) in TABLE {
            if out.iter().any(|h| h.glyph == glyph) {
                continue;
            }
            out.push(EmojiHit {
                glyph,
                name,
                keywords,
            });
            if out.len() >= limit {
                break;
            }
        }
        return out;
    }
    let mut scored: Vec<(u32, usize, EmojiHit)> = TABLE
        .iter()
        .enumerate()
        .filter_map(|(index, &(glyph, name, keywords))| {
            score(name, keywords, &q).map(|s| {
                (
                    s,
                    index,
                    EmojiHit {
                        glyph,
                        name,
                        keywords,
                    },
                )
            })
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, hit)| hit)
        .collect()
}

/// The curated entry for an exact glyph, if it is in the table.
pub fn by_glyph(glyph: &str) -> Option<EmojiHit> {
    TABLE
        .iter()
        .find(|&&(g, _, _)| g == glyph)
        .map(|&(glyph, name, keywords)| EmojiHit {
            glyph,
            name,
            keywords,
        })
}

/// Emoji the user copied from the launcher, most recent first.
/// Persisted next to the launch history.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmojiHistory {
    recent: Vec<String>,
}

impl EmojiHistory {
    #[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// Remember `glyph`, moving it to the front; oldest drop off the cap.
    #[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
    pub fn record(&mut self, glyph: &str) {
        self.recent.retain(|g| g != glyph);
        self.recent.insert(0, glyph.to_owned());
        self.recent.truncate(MAX_RECENT);
    }

    fn path() -> Option<PathBuf> {
        crate::launch_history::state_file("emoji-history.json")
    }

    /// Load the saved recents; a missing or unreadable file means none.
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Write atomically (temp file + rename) so a crash never leaves half a file.
    #[cfg_attr(not(feature = "gpui-backend"), allow(dead_code))]
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_glyphs_and_names_are_unique() {
        let mut glyphs: Vec<&str> = TABLE.iter().map(|(g, _, _)| *g).collect();
        glyphs.sort_unstable();
        let total = glyphs.len();
        glyphs.dedup();
        assert_eq!(glyphs.len(), total, "duplicate emoji glyph in table");
        let mut names: Vec<&str> = TABLE.iter().map(|(_, n, _)| *n).collect();
        names.sort_unstable();
        let total = names.len();
        names.dedup();
        assert_eq!(names.len(), total, "duplicate emoji name in table");
        assert!(total >= 150, "curated table should stay comprehensive");
    }

    #[test]
    fn fire_search_finds_fire_first_and_by_keyword() {
        let hits = search(":fire", &[], 24);
        assert_eq!(hits[0].glyph, "🔥");
        assert_eq!(hits[0].name, "Fire");
        assert_eq!(hits[0].shortcode(), "fire");
        let hits = search("flame", &[], 24);
        assert!(
            hits.iter().any(|h| h.glyph == "🔥"),
            "flame keyword finds fire"
        );
    }

    #[test]
    fn empty_query_shows_recents_first_then_popular_without_duplicates() {
        let recent = vec!["🔥".to_owned(), "😂".to_owned(), "🚀".to_owned()];
        let hits = search(":", &recent, 6);
        assert_eq!(hits[0].glyph, "🔥");
        assert_eq!(hits[1].glyph, "😂");
        assert_eq!(hits[2].glyph, "🚀");
        // Popular order follows the table: the next new glyph is the first
        // popular entry that is not already a recent.
        assert_eq!(hits[3].glyph, "😍");
        let glyphs: Vec<&str> = hits.iter().map(|h| h.glyph).collect();
        let mut unique = glyphs.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), glyphs.len(), "no duplicates");
        // Unknown recent glyphs are skipped, not shown raw.
        let hits = search("", &["not-an-emoji".to_owned()], 2);
        assert_eq!(hits[0].glyph, "😂");
    }

    #[test]
    fn underscored_and_spaced_queries_match() {
        let hits = search("heart_eyes", &[], 5);
        assert_eq!(hits[0].glyph, "😍");
        let hits = search("heart eyes", &[], 5);
        assert_eq!(hits[0].glyph, "😍");
        assert!(search("zzzznope", &[], 5).is_empty());
        assert!(search("fire", &[], 0).is_empty());
    }

    #[test]
    fn by_glyph_and_shortcode_slug() {
        let hit = by_glyph("🚀").unwrap();
        assert_eq!(hit.name, "Rocket");
        assert_eq!(hit.shortcode(), "rocket");
        assert_eq!(
            by_glyph("😍").unwrap().shortcode(),
            "smiling_face_with_heart_eyes"
        );
        assert!(by_glyph("x").is_none());
    }

    #[test]
    fn history_dedupes_moves_to_front_and_caps() {
        let mut h = EmojiHistory::default();
        h.record("🔥");
        h.record("😂");
        h.record("🔥");
        assert_eq!(h.recent(), ["🔥", "😂"]);
        for i in 0..MAX_RECENT {
            h.record(&format!("g{i}"));
        }
        assert_eq!(h.recent.len(), MAX_RECENT);
        assert_eq!(h.recent[0], format!("g{}", MAX_RECENT - 1));
        assert!(!h.recent.contains(&"🔥".to_owned()));
    }

    #[test]
    fn history_round_trips_through_json() {
        let mut h = EmojiHistory::default();
        h.record("🔥");
        h.record("🚀");
        let json = serde_json::to_vec(&h).unwrap();
        let back: EmojiHistory = serde_json::from_slice(&json).unwrap();
        assert_eq!(back, h);
    }
}
