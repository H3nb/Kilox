// SPDX-License-Identifier: GPL-3.0-only
public final class StringGuestProof {
    private static String checkpointCanonical;
    private static String checkpointAlias;
    private static String checkpointCopied;
    private static String retainedIntern;
    private static String pressureSecond;
    private static String pressureAlias;
    private static String pressureInternAlias;
    private static String padding;
    private static Object objectArray;
    private int callbackResult;
    private String constructorLiteral;

    public StringGuestProof() {
        super();
        constructorLiteral = StringLiteralPeer.launchValue();
    }

    public int root() {
        return checkpointRoot();
    }

    public void checkpointCallback() {
        callbackResult = checkpointRoot();
    }

    public void pressureCallback() {
        callbackResult = payloadPressure();
    }

    public void literalCallback() {
        callbackResult = wideLdc();
    }

    public static int checkpointGate() {
        return 42;
    }

    public static int checkpointRoot() {
        char[] key = new char[] {'L', 'A', 'T', 'E'};
        String candidate = new String(key);
        String canonical = candidate.intern();
        String duplicate = new String(key);
        String alias = duplicate.intern();

        char[] copyInput = new char[] {'L', 'A', 'T', 'E'};
        String copied = new String(copyInput);
        copyInput[0] = 'X';
        key = null;
        duplicate = null;
        copyInput = null;
        if (canonical != candidate || alias != canonical || copied == canonical
                || copied.charAt(0) != 'L') {
            return 0;
        }

        checkpointCanonical = canonical;
        checkpointAlias = alias;
        checkpointCopied = copied;
        if (checkpointGate() != 42) {
            return 0;
        }

        String late = "LATE";
        return late == canonical && checkpointAlias == checkpointCanonical
                && checkpointCopied != checkpointCanonical ? 42 : 0;
    }

    public static int arrayThroughObject() {
        char[] units = "AB".toCharArray();
        Object alias = units;
        objectArray = alias;
        return alias == units && units.length == 2 ? 42 : 0;
    }

    public static int constructorsAndUnits() {
        String empty = new String();
        char[] units = new char[] {'A', (char) 0, (char) 0xD800, 'B', (char) 0xDC00, 'Z'};
        String full = new String(units);
        String copy = new String(full);
        String slice = new String(units, 2, 3);
        String literal = StringLiteralPeer.utf16Literal();

        if (empty.length() != 0 || full.length() != 6 || copy == full
                || !copy.equals(full) || slice.length() != 3
                || slice.charAt(0) != 0xD800 || slice.charAt(1) != 'B'
                || slice.charAt(2) != 0xDC00 || !full.equals(literal)) {
            return 0;
        }
        units[0] = 'X';
        return full.charAt(0) == 'A' && full.charAt(1) == 0
                && full.charAt(2) == 0xD800 && full.charAt(4) == 0xDC00 ? 42 : 0;
    }

    public static int valueMethods() {
        char[] units = new char[] {'A', (char) 0, (char) 0xD800, 'B', (char) 0xDC00, 'Z'};
        String value = new String(units);
        if (value.length() != 6 || value.charAt(1) != 0
                || value.charAt(2) != 0xD800 || value.charAt(4) != 0xDC00
                || value.hashCode() != -784939909
                || !value.equals(new String(units)) || value.equals(null)) {
            return 0;
        }

        String left = new String(new char[] {(char) 0xD800});
        String right = new String(new char[] {(char) 0xD801});
        if (left.compareTo(right) != -1 || right.compareTo(left) != 1) {
            return 0;
        }

        char[] destination = new char[] {9, 9, 9, 9, 9, 9};
        value.getChars(1, 5, destination, 1);
        if (destination[0] != 9 || destination[1] != 0 || destination[2] != 0xD800
                || destination[3] != 'B' || destination[4] != 0xDC00
                || destination[5] != 9) {
            return 0;
        }

        String sameRange = value.substring(0, value.length());
        String tail = value.substring(3);
        if (sameRange == value || !sameRange.equals(value) || tail.length() != 3
                || tail.charAt(0) != 'B' || tail.charAt(2) != 'Z') {
            return 0;
        }

        if (value.concat(new String()) != value) {
            return 0;
        }
        String appended = value.concat(new String(new char[] {'!'}));
        if (appended.length() != 7 || appended.charAt(6) != '!') {
            return 0;
        }

        String clean = new String(new char[] {'A', 'B'});
        String trimmedClean = clean.trim();
        String trimmed = new String(new char[] {' ', (char) 1, 'A', ' '}).trim();
        String allWhite = new String(new char[] {' ', (char) 1});
        String allSpace = allWhite.trim();
        if (trimmedClean != clean || trimmed == clean || trimmed.length() != 1
                || trimmed.charAt(0) != 'A' || allSpace.length() != 0
                || allSpace == allWhite) {
            return 0;
        }

        if (value.toString() != value) {
            return 0;
        }
        char[] copiedUnits = value.toCharArray();
        copiedUnits[0] = 'X';
        if (value.charAt(0) != 'A' || copiedUnits == units) {
            return 0;
        }

        String prefix = new String(new char[] {'A', (char) 0});
        String suffix = new String(new char[] {(char) 0xDC00, 'Z'});
        return value.startsWith(prefix) && value.startsWith(prefix, 0)
                && value.endsWith(suffix) ? 42 : 0;
    }

    public static int nullAndRangeFailuresAreAtomic() {
        try {
            new String((String) null);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            new String((char[]) null);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            new String((char[]) null, -1, 1);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            new String(new char[3], -1, 1);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            new String(new char[3], 2, 2);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }

        String value = new String(new char[] {'A', 'B', 'C'});
        try {
            String absent = nullString();
            absent.length();
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            value.charAt(-1);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            value.charAt(3);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            value.substring(-1, 1);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }
        try {
            value.substring(2, 1);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }

        char[] destination = new char[] {7, 8, 9};
        try {
            value.getChars(0, 2, destination, 2);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }
        if (destination[0] != 7 || destination[1] != 8 || destination[2] != 9) {
            return 0;
        }
        try {
            value.getChars(2, 1, destination, 0);
            return 0;
        } catch (IndexOutOfBoundsException expected) {
        }
        if (destination[0] != 7 || destination[1] != 8 || destination[2] != 9) {
            return 0;
        }
        try {
            value.getChars(0, 1, (char[]) null, 0);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            value.concat(null);
            return 0;
        } catch (NullPointerException expected) {
        }
        try {
            value.compareTo(null);
            return 0;
        } catch (NullPointerException expected) {
        }
        return value.equals(null) ? 0 : 42;
    }

    private static String nullString() {
        return null;
    }

    private static int makeTemporaryString() {
        char[] units = new char[300000];
        units[0] = 'A';
        units[299999] = 'Z';
        String value = new String(units);
        units[0] = 'X';
        if (value.length() != 300000 || value.charAt(0) != 'A'
                || value.charAt(299999) != 'Z') {
            return 0;
        }
        units = null;
        return value.length();
    }

    private static String makeRetainedString() {
        char[] units = new char[300000];
        units[0] = 'A';
        units[299999] = 'Z';
        String value = new String(units);
        units[0] = 'X';
        if (value.length() != 300000 || value.charAt(0) != 'A'
                || value.charAt(299999) != 'Z') {
            return null;
        }
        units = null;
        return value;
    }

    public static int payloadPressure() {
        char[] smallUnits = new char[] {'K', 'E', 'E', 'P'};
        String small = new String(smallUnits);
        retainedIntern = small.intern();
        if (retainedIntern != small || checkpointGate() != 42) {
            return 0;
        }
        retainedIntern = null;
        small = null;
        smallUnits = null;
        if (makeTemporaryString() != 300000) {
            return 0;
        }

        String retained = makeRetainedString();
        if (retained == null) {
            return 0;
        }
        pressureSecond = retained;
        pressureAlias = retained;
        retained = null;
        if (checkpointGate() != 42) {
            return 0;
        }

        String literal = "KEEP";
        String duplicate = new String(new char[] {'K', 'E', 'E', 'P'});
        pressureInternAlias = duplicate.intern();
        return pressureSecond == pressureAlias && pressureSecond.length() == 300000
                && pressureInternAlias == literal ? 42 : 0;
    }

    public static int wideLdc() {
        String value = wideLiteral();
        String repeated = wideLiteral();
        String peer = StringLiteralPeer.sameValue();
        String peerRepeated = StringLiteralPeer.sameValue();
        return value.length() == 11 && value.charAt(0) == 'W'
                && value.charAt(10) == 'R' && repeated == value
                && peer == peerRepeated && peer == value ? 42 : 0;
    }

    private static void poolPadding() {
        padding = "PAD000";
        padding = "PAD001";
        padding = "PAD002";
        padding = "PAD003";
        padding = "PAD004";
        padding = "PAD005";
        padding = "PAD006";
        padding = "PAD007";
        padding = "PAD008";
        padding = "PAD009";
        padding = "PAD010";
        padding = "PAD011";
        padding = "PAD012";
        padding = "PAD013";
        padding = "PAD014";
        padding = "PAD015";
        padding = "PAD016";
        padding = "PAD017";
        padding = "PAD018";
        padding = "PAD019";
        padding = "PAD020";
        padding = "PAD021";
        padding = "PAD022";
        padding = "PAD023";
        padding = "PAD024";
        padding = "PAD025";
        padding = "PAD026";
        padding = "PAD027";
        padding = "PAD028";
        padding = "PAD029";
        padding = "PAD030";
        padding = "PAD031";
        padding = "PAD032";
        padding = "PAD033";
        padding = "PAD034";
        padding = "PAD035";
        padding = "PAD036";
        padding = "PAD037";
        padding = "PAD038";
        padding = "PAD039";
        padding = "PAD040";
        padding = "PAD041";
        padding = "PAD042";
        padding = "PAD043";
        padding = "PAD044";
        padding = "PAD045";
        padding = "PAD046";
        padding = "PAD047";
        padding = "PAD048";
        padding = "PAD049";
        padding = "PAD050";
        padding = "PAD051";
        padding = "PAD052";
        padding = "PAD053";
        padding = "PAD054";
        padding = "PAD055";
        padding = "PAD056";
        padding = "PAD057";
        padding = "PAD058";
        padding = "PAD059";
        padding = "PAD060";
        padding = "PAD061";
        padding = "PAD062";
        padding = "PAD063";
        padding = "PAD064";
        padding = "PAD065";
        padding = "PAD066";
        padding = "PAD067";
        padding = "PAD068";
        padding = "PAD069";
        padding = "PAD070";
        padding = "PAD071";
        padding = "PAD072";
        padding = "PAD073";
        padding = "PAD074";
        padding = "PAD075";
        padding = "PAD076";
        padding = "PAD077";
        padding = "PAD078";
        padding = "PAD079";
        padding = "PAD080";
        padding = "PAD081";
        padding = "PAD082";
        padding = "PAD083";
        padding = "PAD084";
        padding = "PAD085";
        padding = "PAD086";
        padding = "PAD087";
        padding = "PAD088";
        padding = "PAD089";
        padding = "PAD090";
        padding = "PAD091";
        padding = "PAD092";
        padding = "PAD093";
        padding = "PAD094";
        padding = "PAD095";
        padding = "PAD096";
        padding = "PAD097";
        padding = "PAD098";
        padding = "PAD099";
        padding = "PAD100";
        padding = "PAD101";
        padding = "PAD102";
        padding = "PAD103";
        padding = "PAD104";
        padding = "PAD105";
        padding = "PAD106";
        padding = "PAD107";
        padding = "PAD108";
        padding = "PAD109";
        padding = "PAD110";
        padding = "PAD111";
        padding = "PAD112";
        padding = "PAD113";
        padding = "PAD114";
        padding = "PAD115";
        padding = "PAD116";
        padding = "PAD117";
        padding = "PAD118";
        padding = "PAD119";
        padding = "PAD120";
        padding = "PAD121";
        padding = "PAD122";
        padding = "PAD123";
        padding = "PAD124";
        padding = "PAD125";
        padding = "PAD126";
        padding = "PAD127";
        padding = "PAD128";
        padding = "PAD129";
        padding = "PAD130";
        padding = "PAD131";
        padding = "PAD132";
        padding = "PAD133";
        padding = "PAD134";
        padding = "PAD135";
        padding = "PAD136";
        padding = "PAD137";
        padding = "PAD138";
        padding = "PAD139";
        padding = "PAD140";
        padding = "PAD141";
        padding = "PAD142";
        padding = "PAD143";
        padding = "PAD144";
        padding = "PAD145";
        padding = "PAD146";
        padding = "PAD147";
        padding = "PAD148";
        padding = "PAD149";
        padding = "PAD150";
        padding = "PAD151";
        padding = "PAD152";
        padding = "PAD153";
        padding = "PAD154";
        padding = "PAD155";
        padding = "PAD156";
        padding = "PAD157";
        padding = "PAD158";
        padding = "PAD159";
        padding = "PAD160";
        padding = "PAD161";
        padding = "PAD162";
        padding = "PAD163";
        padding = "PAD164";
        padding = "PAD165";
        padding = "PAD166";
        padding = "PAD167";
        padding = "PAD168";
        padding = "PAD169";
        padding = "PAD170";
        padding = "PAD171";
        padding = "PAD172";
        padding = "PAD173";
        padding = "PAD174";
        padding = "PAD175";
        padding = "PAD176";
        padding = "PAD177";
        padding = "PAD178";
        padding = "PAD179";
        padding = "PAD180";
        padding = "PAD181";
        padding = "PAD182";
        padding = "PAD183";
        padding = "PAD184";
        padding = "PAD185";
        padding = "PAD186";
        padding = "PAD187";
        padding = "PAD188";
        padding = "PAD189";
        padding = "PAD190";
        padding = "PAD191";
        padding = "PAD192";
        padding = "PAD193";
        padding = "PAD194";
        padding = "PAD195";
        padding = "PAD196";
        padding = "PAD197";
        padding = "PAD198";
        padding = "PAD199";
        padding = "PAD200";
        padding = "PAD201";
        padding = "PAD202";
        padding = "PAD203";
        padding = "PAD204";
        padding = "PAD205";
        padding = "PAD206";
        padding = "PAD207";
        padding = "PAD208";
        padding = "PAD209";
        padding = "PAD210";
        padding = "PAD211";
        padding = "PAD212";
        padding = "PAD213";
        padding = "PAD214";
        padding = "PAD215";
        padding = "PAD216";
        padding = "PAD217";
        padding = "PAD218";
        padding = "PAD219";
        padding = "PAD220";
        padding = "PAD221";
        padding = "PAD222";
        padding = "PAD223";
        padding = "PAD224";
        padding = "PAD225";
        padding = "PAD226";
        padding = "PAD227";
        padding = "PAD228";
        padding = "PAD229";
        padding = "PAD230";
        padding = "PAD231";
        padding = "PAD232";
        padding = "PAD233";
        padding = "PAD234";
        padding = "PAD235";
        padding = "PAD236";
        padding = "PAD237";
        padding = "PAD238";
        padding = "PAD239";
        padding = "PAD240";
        padding = "PAD241";
        padding = "PAD242";
        padding = "PAD243";
        padding = "PAD244";
        padding = "PAD245";
        padding = "PAD246";
        padding = "PAD247";
        padding = "PAD248";
        padding = "PAD249";
        padding = "PAD250";
        padding = "PAD251";
        padding = "PAD252";
        padding = "PAD253";
        padding = "PAD254";
        padding = "PAD255";
        padding = "PAD256";
        padding = "PAD257";
        padding = "PAD258";
        padding = "PAD259";
        padding = "PAD260";
        padding = "PAD261";
        padding = "PAD262";
        padding = "PAD263";
        padding = "PAD264";
        padding = "PAD265";
        padding = "PAD266";
        padding = "PAD267";
        padding = "PAD268";
        padding = "PAD269";
        padding = "PAD270";
        padding = "PAD271";
        padding = "PAD272";
        padding = "PAD273";
        padding = "PAD274";
        padding = "PAD275";
        padding = "PAD276";
        padding = "PAD277";
        padding = "PAD278";
        padding = "PAD279";
    }

    private static String wideLiteral() {
        return "WIDE_MARKER";
    }
}

