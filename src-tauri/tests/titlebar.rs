use vang::titlebar::colorref;

#[test]
fn a_colorref_holds_red_in_its_lowest_byte(){assert_eq!(colorref([0x11,0x22,0x33]),0x0033_2211);}
