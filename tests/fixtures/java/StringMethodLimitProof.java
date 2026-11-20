// SPDX-License-Identifier: GPL-3.0-only
public final class StringMethodLimitProof {
    private static String retained;

    public StringMethodLimitProof() {
        super();
    }

    public static int root() {
        new StringMethodLimitProof();
        String empty = new String();
        String copy = new String(empty);
        String chars = new String(new char[0]);
        retained = new String(new char[0], 0, 0);
        String bytes = new String(new byte[0]);
        String slice = new String(new byte[0], 0, 0);
        if (empty.length() + copy.length() + chars.length() + retained.length()
                + bytes.length() + slice.length() != 0) {
            return 0;
        }
        return part0();
    }

    public static int part0() { return part1(); }
    public static int part1() { return part2(); }
    public static int part2() { return part3(); }
    public static int part3() { return part4(); }
    public static int part4() { return part5(); }
    public static int part5() { return part6(); }
    public static int part6() { return part7(); }
    public static int part7() { return part8(); }
    public static int part8() { return part9(); }
    public static int part9() { return part10(); }
    public static int part10() { return part11(); }
    public static int part11() { return part12(); }
    public static int part12() { return part13(); }
    public static int part13() { return part14(); }
    public static int part14() { return part15(); }
    public static int part15() { return part16(); }
    public static int part16() { return part17(); }
    public static int part17() { return part18(); }
    public static int part18() { return part19(); }
    public static int part19() { return part20(); }
    public static int part20() { return part21(); }
    public static int part21() { return part22(); }
    public static int part22() { return part23(); }
    public static int part23() { return part24(); }
    public static int part24() { return part25(); }
    public static int part25() { return part26(); }
    public static int part26() { return part27(); }
    public static int part27() { return part28(); }
    public static int part28() { return part29(); }
    public static int part29() { return part30(); }
    public static int part30() { return part31(); }
    public static int part31() { return part32(); }
    public static int part32() { return part33(); }
    public static int part33() { return part34(); }
    public static int part34() { return part35(); }
    public static int part35() { return part36(); }
    public static int part36() { return part37(); }
    public static int part37() { return part38(); }
    public static int part38() { return part39(); }
    public static int part39() { return part40(); }
    public static int part40() { return part41(); }
    public static int part41() { return part42(); }
    public static int part42() { return part43(); }
    public static int part43() { return part44(); }
    public static int part44() { return part45(); }
    public static int part45() { return part46(); }
    public static int part46() { return part47(); }
    public static int part47() { return part48(); }
    public static int part48() { return part49(); }
    public static int part49() { return part50(); }
    public static int part50() { return part51(); }
    public static int part51() { return part52(); }
    public static int part52() { return part53(); }
    public static int part53() { return part54(); }
    public static int part54() { return part55(); }
    public static int part55() { return part56(); }
    public static int part56() { return part57(); }
    public static int part57() { return part58(); }
    public static int part58() { return part59(); }
    public static int part59() { return part60(); }
    public static int part60() { return part61(); }
    public static int part61() { return 42; }
}
