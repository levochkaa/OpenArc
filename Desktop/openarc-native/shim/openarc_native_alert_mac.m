// The shell's alerts on macOS, as the AppKit interface's `BrowserAlert` (Sources/Browser/NativeUI/BrowserAlert.swift):
// the same card, geometry and colors, so both interfaces show the same sheet.

#import "openarc_native_alert_mac.h"

#import <QuartzCore/QuartzCore.h>

// Geometry, as `BrowserChromeLayout.alert*`.
static const CGFloat kWidth = 450;
static const CGFloat kInset = 38;
static const CGFloat kIconSize = 62;
static const CGFloat kIconRadius = 13;
static const CGFloat kSymbolPointSize = 26;
static const CGFloat kIconTitleSpacing = 17;
static const CGFloat kTitleMessageSpacing = 16;
static const CGFloat kTitleFieldSpacing = 24;
static const CGFloat kMessageButtonsSpacing = 38;
static const CGFloat kFieldButtonsSpacing = 22;
static const CGFloat kTitleFontSize = 17;
static const CGFloat kMessageFontSize = 14;
static const CGFloat kTitleLineHeight = 21;
static const CGFloat kMessageLineHeight = 17;
static const CGFloat kFieldHeight = 36;
static const CGFloat kFieldRadius = 5;
static const CGFloat kFieldTextInset = 8;
static const CGFloat kButtonInset = 28;
static const CGFloat kButtonSpacing = 8;
static const CGFloat kButtonHeight = 36;
static const CGFloat kButtonRadius = 6;
static const CGFloat kButtonPadding = 12;
static const CGFloat kButtonFontSize = 13;
static const CGFloat kHintSpacing = 8;
static const CGFloat kHintRadius = 4;
static const NSSize kEscapeHint = {35, 20};
static const CGFloat kEscapeHintFontSize = 11;
static const NSSize kReturnHint = {27, 19};
static const CGFloat kReturnGlyphPointSize = 10;

static CGFloat ContentWidth(void) {
  return kWidth - kInset * 2;
}

static NSColor* RGBA(CGFloat red, CGFloat green, CGFloat blue, CGFloat alpha) {
  return [NSColor colorWithSRGBRed:red / 255 green:green / 255 blue:blue / 255 alpha:alpha];
}

static NSColor* AlertColor(NSColor* light, NSColor* dark) {
  return [NSColor colorWithName:nil
                    dynamicProvider:^NSColor*(NSAppearance* appearance) {
                      BOOL isDark = [[appearance bestMatchFromAppearancesWithNames:@[
                        NSAppearanceNameDarkAqua, NSAppearanceNameAqua
                      ]] isEqualToString:NSAppearanceNameDarkAqua];
                      return isDark ? dark : light;
                    }];
}

// Colors, as `BrowserChromeColors.alert*`.
static NSColor* AlertBackground(void) { return AlertColor(RGBA(250, 251, 255, 1), RGBA(21, 28, 48, 1)); }
static NSColor* AlertTitle(void) { return AlertColor(RGBA(24, 27, 31, 1), RGBA(255, 255, 255, 1)); }
static NSColor* AlertMessage(void) { return AlertColor(RGBA(67, 72, 96, 1), RGBA(184, 186, 197, 1)); }
static NSColor* AlertIconTile(void) { return AlertColor(RGBA(16, 19, 77, 0.1), RGBA(195, 194, 253, 0.2)); }
static NSColor* AlertIconSymbol(void) { return AlertColor(RGBA(24, 27, 31, 1), RGBA(255, 255, 255, 1)); }
static NSColor* AlertSecondaryFill(void) { return AlertColor(RGBA(255, 255, 255, 1), RGBA(48, 47, 99, 1)); }
static NSColor* AlertSecondaryBorder(void) { return AlertColor(RGBA(219, 219, 219, 1), RGBA(99, 98, 174, 1)); }
static NSColor* AlertSecondaryShadow(void) { return AlertColor(RGBA(226, 226, 226, 1), RGBA(0, 0, 0, 0)); }
static NSColor* AlertSecondaryText(void) { return AlertColor(RGBA(23, 23, 23, 1), RGBA(235, 235, 240, 1)); }
static NSColor* AlertEscapeHintFill(void) { return AlertColor(RGBA(0, 0, 0, 0.1), RGBA(199, 192, 215, 0.2)); }
static NSColor* AlertEscapeHintText(void) { return AlertColor(RGBA(114, 114, 114, 1), RGBA(183, 183, 224, 1)); }
static NSColor* AlertPrimaryFill(void) { return RGBA(49, 57, 251, 1); }
static NSColor* AlertPrimaryRing(void) { return AlertColor(RGBA(255, 255, 255, 0), RGBA(255, 255, 255, 0.2)); }
static NSColor* AlertPrimaryShadow(void) { return AlertColor(RGBA(52, 56, 178, 1), RGBA(90, 97, 252, 0.5)); }
static NSColor* AlertDestructiveFill(void) { return RGBA(245, 55, 20, 1); }
static NSColor* AlertDestructiveShadow(void) { return RGBA(180, 37, 10, 0.3); }
static NSColor* AlertReturnHintFill(void) { return RGBA(255, 255, 255, 0.1); }
static NSColor* AlertReturnHintRing(void) { return RGBA(255, 255, 255, 0.2); }
static NSColor* AlertReturnHintGlyph(void) { return RGBA(255, 255, 255, 0.9); }
static NSColor* AlertFieldFill(void) { return AlertColor(RGBA(255, 255, 255, 1), RGBA(255, 255, 255, 0.15)); }
static NSColor* AlertFieldBorder(void) { return AlertColor(RGBA(219, 219, 219, 1), RGBA(255, 255, 255, 0.3)); }

static BOOL IsDark(NSView* view) {
  return [[view.effectiveAppearance bestMatchFromAppearancesWithNames:@[
    NSAppearanceNameDarkAqua, NSAppearanceNameAqua
  ]] isEqualToString:NSAppearanceNameDarkAqua];
}

static NSSet<NSString*>* CancelTitles(void) {
  return [NSSet setWithObjects:@"Cancel", nil];
}

#pragma mark - Button

/// The button's cell keeps its title, key and accessibility but draws nothing: the button's layers draw it.
@interface OAAlertButtonCell : NSButtonCell
@end

@implementation OAAlertButtonCell
- (void)drawWithFrame:(NSRect)cellFrame inView:(NSView*)controlView {
}
- (void)drawInteriorWithFrame:(NSRect)cellFrame inView:(NSView*)controlView {
}
- (void)drawBezelWithFrame:(NSRect)frame inView:(NSView*)controlView {
}
- (NSRect)drawTitle:(NSAttributedString*)title withFrame:(NSRect)frame inView:(NSView*)controlView {
  return NSZeroRect;
}
@end

/// A text layer draws later, outside the appearance: its color is resolved now.
static NSColor* Resolved(NSColor* color) {
  return [NSColor colorWithCGColor:color.CGColor] ?: color;
}

@interface OAAlertButton : NSButton
@property(nonatomic) BOOL answersEscape;
@property(nonatomic) BOOL hovered;
@property(nonatomic) BOOL pressed;
@end

@implementation OAAlertButton

+ (Class)cellClass {
  return OAAlertButtonCell.class;
}

- (instancetype)initWithTitle:(NSString*)title {
  if ((self = [super initWithFrame:NSZeroRect])) {
    self.title = title;
    self.bordered = NO;
    self.bezelStyle = NSBezelStyleRegularSquare;
    [self setButtonType:NSButtonTypeMomentaryPushIn];
    self.wantsLayer = YES;
    self.focusRingType = NSFocusRingTypeNone;
    self.font = [NSFont systemFontOfSize:kButtonFontSize];
  }
  return self;
}

- (BOOL)isFlipped {
  return YES;
}

- (BOOL)wantsUpdateLayer {
  return YES;
}

- (int)hint {  // 0 none, 1 return, 2 escape
  if ([self.keyEquivalent isEqualToString:@"\r"]) return 1;
  if ([self.keyEquivalent isEqualToString:@"\e"] && !self.answersEscape) return 2;
  return 0;
}

- (int)style {  // 0 primary, 1 destructive, 2 secondary
  if (self.hasDestructiveAction) return 1;
  return [self.keyEquivalent isEqualToString:@"\r"] ? 0 : 2;
}

- (NSSize)intrinsicContentSize {
  CGFloat titleWidth = ceil([self.title sizeWithAttributes:@{NSFontAttributeName : self.font}].width);
  CGFloat width = kButtonPadding * 2 + titleWidth;
  int hint = [self hint];
  if (hint) width += kHintSpacing + (hint == 1 ? kReturnHint.width : kEscapeHint.width);
  return NSMakeSize(width, kButtonHeight);
}

- (void)sizeToFit {
  [self setFrameSize:self.intrinsicContentSize];
}

- (void)updateTrackingAreas {
  [super updateTrackingAreas];
  for (NSTrackingArea* area in self.trackingAreas) [self removeTrackingArea:area];
  [self addTrackingArea:[[NSTrackingArea alloc]
                            initWithRect:self.bounds
                                 options:NSTrackingMouseEnteredAndExited | NSTrackingActiveAlways | NSTrackingInVisibleRect
                                   owner:self
                                userInfo:nil]];
}

- (void)mouseEntered:(NSEvent*)event {
  self.hovered = YES;
  self.needsDisplay = YES;
}

- (void)mouseExited:(NSEvent*)event {
  self.hovered = NO;
  self.needsDisplay = YES;
}

- (void)mouseDown:(NSEvent*)event {
  self.pressed = YES;
  self.needsDisplay = YES;
  [super mouseDown:event];
  self.pressed = NO;
  self.needsDisplay = YES;
}

- (void)drawRect:(NSRect)dirtyRect {
}

- (void)viewDidChangeEffectiveAppearance {
  [super viewDidChangeEffectiveAppearance];
  self.needsDisplay = YES;
}

static CALayer* RoundedLayer(NSRect frame, CGFloat radius, NSColor* fill) {
  CALayer* layer = [CALayer layer];
  layer.frame = frame;
  layer.cornerRadius = radius;
  layer.cornerCurve = kCACornerCurveContinuous;
  layer.backgroundColor = fill.CGColor;
  return layer;
}

- (void)updateLayer {
  CALayer* layer = self.layer;
  layer.masksToBounds = NO;
  [self.effectiveAppearance performAsCurrentDrawingAppearance:^{
    [self paint:layer];
  }];
}

- (void)paint:(CALayer*)layer {
  int style = [self style];
  NSColor* fill;
  NSColor* text;
  NSColor* border = nil;
  NSColor* shadow = nil;
  switch (style) {
    case 0:
      fill = AlertPrimaryFill();
      text = NSColor.whiteColor;
      border = AlertPrimaryRing();
      shadow = AlertPrimaryShadow();
      break;
    case 1:
      fill = AlertDestructiveFill();
      text = NSColor.whiteColor;
      shadow = AlertDestructiveShadow();
      break;
    default:
      fill = AlertSecondaryFill();
      text = AlertSecondaryText();
      border = AlertSecondaryBorder();
      shadow = AlertSecondaryShadow();
      break;
  }
  NSColor* overlay = nil;
  CGFloat amount = 0;
  if (self.pressed) {
    overlay = NSColor.blackColor;
    amount = style == 2 ? 0.1 : 0.15;
  } else if (self.hovered) {
    overlay = style == 2 && IsDark(self) ? NSColor.whiteColor : NSColor.blackColor;
    amount = 0.1;
  }
  NSColor* shown = overlay ? ([fill blendedColorWithFraction:amount ofColor:overlay] ?: fill) : fill;

  layer.sublayers = nil;
  if (shadow && shadow.alphaComponent > 0) {
    [layer addSublayer:RoundedLayer(NSOffsetRect(self.bounds, 0, 2), kButtonRadius, shadow)];
  }
  [layer addSublayer:RoundedLayer(self.bounds, kButtonRadius, shown)];
  if (border && border.alphaComponent > 0) {
    CALayer* ring = RoundedLayer(NSInsetRect(self.bounds, -0.5, -0.5), kButtonRadius + 0.5, NSColor.clearColor);
    ring.borderWidth = 1;
    ring.borderColor = border.CGColor;
    [layer addSublayer:ring];
  }

  CGFloat scale = self.window.backingScaleFactor ?: 2;
  NSSize titleSize = [self.title sizeWithAttributes:@{NSFontAttributeName : self.font}];
  CATextLayer* label = [CATextLayer layer];
  label.string = [[NSAttributedString alloc]
      initWithString:self.title
          attributes:@{NSFontAttributeName : self.font, NSForegroundColorAttributeName : Resolved(text)}];
  label.contentsScale = scale;
  label.frame = NSMakeRect(kButtonPadding, floor((NSHeight(self.bounds) - titleSize.height) / 2),
                           ceil(titleSize.width) + 1, ceil(titleSize.height));
  [layer addSublayer:label];

  int hint = [self hint];
  if (!hint) return;
  CGFloat hintX = kButtonPadding + ceil(titleSize.width) + kHintSpacing;
  if (hint == 2) {
    NSRect chipFrame = NSMakeRect(hintX, floor((NSHeight(self.bounds) - kEscapeHint.height) / 2), kEscapeHint.width,
                                  kEscapeHint.height);
    [layer addSublayer:RoundedLayer(chipFrame, kHintRadius, AlertEscapeHintFill())];
    NSFont* hintFont = [NSFont systemFontOfSize:kEscapeHintFontSize weight:NSFontWeightSemibold];
    NSSize keySize = [@"ESC" sizeWithAttributes:@{NSFontAttributeName : hintFont}];
    CATextLayer* key = [CATextLayer layer];
    key.string = [[NSAttributedString alloc]
        initWithString:@"ESC"
            attributes:@{NSFontAttributeName : hintFont, NSForegroundColorAttributeName : Resolved(AlertEscapeHintText())}];
    key.contentsScale = scale;
    key.frame = NSMakeRect(NSMinX(chipFrame) + floor((kEscapeHint.width - keySize.width) / 2),
                           NSMinY(chipFrame) + floor((kEscapeHint.height - keySize.height) / 2),
                           ceil(keySize.width) + 1, ceil(keySize.height));
    [layer addSublayer:key];
    return;
  }
  NSRect chipFrame = NSMakeRect(hintX, floor((NSHeight(self.bounds) - kReturnHint.height) / 2), kReturnHint.width,
                                kReturnHint.height);
  [layer addSublayer:RoundedLayer(chipFrame, kHintRadius, AlertReturnHintFill())];
  CALayer* ring = RoundedLayer(NSInsetRect(chipFrame, -1, -1), kHintRadius + 1, NSColor.clearColor);
  ring.borderWidth = 2;
  ring.borderColor = AlertReturnHintRing().CGColor;
  [layer addSublayer:ring];
  NSImageSymbolConfiguration* config = [[NSImageSymbolConfiguration configurationWithPointSize:kReturnGlyphPointSize
                                                                                         weight:NSFontWeightSemibold]
      configurationByApplyingConfiguration:[NSImageSymbolConfiguration
                                               configurationWithPaletteColors:@[ AlertReturnHintGlyph() ]]];
  NSImage* glyph = [[NSImage imageWithSystemSymbolName:@"return" accessibilityDescription:nil]
      imageWithSymbolConfiguration:config];
  if (glyph) {
    CALayer* image = [CALayer layer];
    NSSize glyphSize = glyph.size;
    image.frame = NSIntegralRect(NSMakeRect(NSMidX(chipFrame) - glyphSize.width / 2,
                                            NSMidY(chipFrame) - glyphSize.height / 2, glyphSize.width,
                                            glyphSize.height));
    image.contents = glyph;
    image.contentsGravity = kCAGravityResizeAspect;
    image.contentsScale = scale;
    [layer addSublayer:image];
  }
}

@end

#pragma mark - Field

@interface OAAlertTextFieldCell : NSTextFieldCell
@end

@implementation OAAlertTextFieldCell

- (NSRect)drawingRectForBounds:(NSRect)rect {
  NSRect base = [super drawingRectForBounds:NSInsetRect(rect, kFieldTextInset, 0)];
  CGFloat height = [self cellSizeForBounds:rect].height;
  return NSMakeRect(NSMinX(base), NSMidY(rect) - height / 2, NSWidth(base), height);
}

- (void)editWithFrame:(NSRect)rect inView:(NSView*)controlView editor:(NSText*)textObj delegate:(id)delegate
                event:(NSEvent*)event {
  [super editWithFrame:[self drawingRectForBounds:rect] inView:controlView editor:textObj delegate:delegate event:event];
}

- (void)selectWithFrame:(NSRect)rect inView:(NSView*)controlView editor:(NSText*)textObj delegate:(id)delegate
                  start:(NSInteger)selStart length:(NSInteger)selLength {
  [super selectWithFrame:[self drawingRectForBounds:rect]
                  inView:controlView
                  editor:textObj
                delegate:delegate
                   start:selStart
                  length:selLength];
}

@end

@interface OAAlertTextField : NSTextField
@end

@implementation OAAlertTextField

- (BOOL)wantsUpdateLayer {
  return YES;
}

- (void)updateLayer {
  CALayer* layer = self.layer;
  [self.effectiveAppearance performAsCurrentDrawingAppearance:^{
    layer.backgroundColor = AlertFieldFill().CGColor;
    layer.borderColor = AlertFieldBorder().CGColor;
  }];
  layer.borderWidth = 1;
  layer.cornerRadius = kFieldRadius;
  layer.cornerCurve = kCACornerCurveContinuous;
}

@end

#pragma mark - Card

@interface OAAlertCardView : NSView
@property(nonatomic, strong) NSView* tile;
@end

@implementation OAAlertCardView

- (BOOL)isFlipped {
  return YES;
}

- (BOOL)wantsUpdateLayer {
  return YES;
}

- (void)updateLayer {
  [self.effectiveAppearance performAsCurrentDrawingAppearance:^{
    self.layer.backgroundColor = AlertBackground().CGColor;
    self.tile.layer.backgroundColor = AlertIconTile().CGColor;
  }];
}

/// A wrapping label whose lines stand `lineHeight` apart, so the card's height follows its line count.
static NSTextField* Label(NSString* text, NSFont* font, NSColor* color, CGFloat lineHeight, CGFloat width) {
  NSTextField* field = [NSTextField wrappingLabelWithString:text];
  NSMutableParagraphStyle* paragraph = [[NSMutableParagraphStyle alloc] init];
  paragraph.minimumLineHeight = lineHeight;
  paragraph.maximumLineHeight = lineHeight;
  paragraph.lineBreakMode = NSLineBreakByWordWrapping;
  field.attributedStringValue = [[NSAttributedString alloc]
      initWithString:text
          attributes:@{
            NSFontAttributeName : font,
            NSForegroundColorAttributeName : color,
            NSParagraphStyleAttributeName : paragraph,
            NSBaselineOffsetAttributeName : @((lineHeight - (font.ascender - font.descender)) / 2),
          }];
  field.selectable = NO;
  field.preferredMaxLayoutWidth = width;
  CGFloat height = ceil([field.cell cellSizeForBounds:NSMakeRect(0, 0, width, CGFLOAT_MAX)].height);
  field.frame = NSMakeRect(0, 0, width, height);
  return field;
}

- (void)configureIcon:(NSImage*)icon
           symbolName:(NSString*)symbolName
                title:(NSString*)title
              message:(NSString*)message
            accessory:(NSView*)accessory
          suppression:(NSButton*)suppression
              buttons:(NSArray<OAAlertButton*>*)buttons {
  self.wantsLayer = YES;
  for (NSView* view in [self.subviews copy]) [view removeFromSuperview];
  CGFloat width = ContentWidth();
  CGFloat y = kInset;
  NSImage* symbol = nil;
  if (!icon && symbolName.length) {
    symbol = [[NSImage imageWithSystemSymbolName:symbolName accessibilityDescription:nil]
        imageWithSymbolConfiguration:[NSImageSymbolConfiguration configurationWithPointSize:kSymbolPointSize
                                                                                     weight:NSFontWeightRegular]];
  }
  if (icon) {
    NSImageView* view = [NSImageView imageViewWithImage:icon];
    view.imageScaling = NSImageScaleProportionallyUpOrDown;
    view.frame = NSMakeRect(kInset, y, kIconSize, kIconSize);
    [view setAccessibilityElement:NO];
    [self addSubview:view];
    y += kIconSize + kIconTitleSpacing;
  } else if (symbol) {
    if (!self.tile) self.tile = [[NSView alloc] init];
    self.tile.frame = NSMakeRect(kInset, y, kIconSize, kIconSize);
    self.tile.wantsLayer = YES;
    self.tile.layer.cornerRadius = kIconRadius;
    self.tile.layer.cornerCurve = kCACornerCurveContinuous;
    NSImageView* glyph = [NSImageView imageViewWithImage:symbol];
    glyph.contentTintColor = AlertIconSymbol();
    glyph.frame = self.tile.bounds;
    glyph.imageAlignment = NSImageAlignCenter;
    [glyph setAccessibilityElement:NO];
    self.tile.subviews = @[ glyph ];
    [self addSubview:self.tile];
    y += kIconSize + kIconTitleSpacing;
  } else {
    y += kIconTitleSpacing;
  }

  NSTextField* titleField =
      Label(title ?: @"", [NSFont systemFontOfSize:kTitleFontSize weight:NSFontWeightBold], AlertTitle(), kTitleLineHeight,
            width);
  [titleField setFrameOrigin:NSMakePoint(kInset, y)];
  [self addSubview:titleField];
  y = NSMaxY(titleField.frame);
  CGFloat gap = kMessageButtonsSpacing;
  if (message.length) {
    NSTextField* messageField = Label(message, [NSFont systemFontOfSize:kMessageFontSize], AlertMessage(), kMessageLineHeight, width);
    // Several full addresses can be taller than the screen. Keep the question and buttons in view.
    CGFloat limit = 16 * kMessageLineHeight;
    NSView* body = messageField;
    if (NSHeight(messageField.frame) > limit) {
      NSScrollView* scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, width, limit)];
      scroll.drawsBackground = NO;
      scroll.hasVerticalScroller = YES;
      scroll.hasHorizontalScroller = NO;
      CGFloat available = scroll.contentSize.width;
      if (available < width) {
        messageField = Label(message, [NSFont systemFontOfSize:kMessageFontSize], AlertMessage(), kMessageLineHeight,
                             available);
      }
      scroll.documentView = messageField;
      [messageField scrollPoint:NSMakePoint(0, messageField.isFlipped ? 0 : NSHeight(messageField.frame) - limit)];
      body = scroll;
    }
    [body setFrameOrigin:NSMakePoint(kInset, y + kTitleMessageSpacing)];
    [self addSubview:body];
    y = NSMaxY(body.frame);
  }
  if (accessory) {
    BOOL isField = [accessory isKindOfClass:NSTextField.class];
    y += message.length ? kTitleMessageSpacing : kTitleFieldSpacing;
    NSRect frame = accessory.frame;
    if (isField || NSWidth(frame) > width) frame.size.width = width;
    if (isField) frame.size.height = kFieldHeight;
    frame.origin = NSMakePoint(kInset, y);
    accessory.frame = frame;
    [self addSubview:accessory];
    y = NSMaxY(frame);
    gap = kFieldButtonsSpacing;
  }
  if (suppression) {
    [suppression sizeToFit];
    [suppression setFrameOrigin:NSMakePoint(kInset - 2, y + kTitleMessageSpacing)];
    [self addSubview:suppression];
    y = NSMaxY(suppression.frame);
    gap = kFieldButtonsSpacing;
  }

  y += gap;
  CGFloat x = kWidth - kButtonInset;
  for (OAAlertButton* button in buttons) {
    [button sizeToFit];
    x -= NSWidth(button.frame);
    [button setFrameOrigin:NSMakePoint(x, y)];
    [self addSubview:button];
    x -= kButtonSpacing;
  }
  CGFloat overflow = MAX(0, kButtonInset - x - kButtonSpacing);
  if (overflow > 0) {
    for (OAAlertButton* button in buttons) [button setFrameOrigin:NSMakePoint(NSMinX(button.frame) + overflow, y)];
  }
  y += kButtonHeight + kButtonInset;
  self.frame = NSMakeRect(0, 0, kWidth + overflow, y);
  self.needsDisplay = YES;
}

@end

#pragma mark - Panel

@class OAAlert;

@interface OAAlertPanel : NSPanel
@property(nonatomic, weak) OAAlert* alert;
@end

@interface OAAlert ()
- (void)cancel;
@end

@implementation OAAlertPanel

- (BOOL)canBecomeKeyWindow {
  return YES;
}

- (void)cancelOperation:(id)sender {
  [self.alert cancel];
}

- (BOOL)performKeyEquivalent:(NSEvent*)event {
  if (event.keyCode == 53 && (event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == 0) {
    [self.alert cancel];
    return YES;
  }
  return [super performKeyEquivalent:event];
}

@end

#pragma mark - Alert

void OAPerformOnMainRunLoop(void (^block)(void)) {
  CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopCommonModes, block);
  CFRunLoopWakeUp(CFRunLoopGetMain());
}

@implementation OAAlert {
  OAAlertPanel* _panel;
  OAAlertCardView* _card;
  NSMutableArray<NSButton*>* _buttons;
  NSButton* _suppression;
  NSButton* _cancellation;
  void (^_completion)(NSModalResponse);
  OAAlert* _retained;
  BOOL _runningModal;
}

- (instancetype)init {
  if ((self = [super init])) {
    _messageText = @"";
    _informativeText = @"";
    _buttons = [NSMutableArray array];
    _panel = [[OAAlertPanel alloc]
        initWithContentRect:NSMakeRect(0, 0, kWidth, 200)
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskFullSizeContentView | NSWindowStyleMaskDocModalWindow
                    backing:NSBackingStoreBuffered
                      defer:YES];
    _panel.titlebarAppearsTransparent = YES;
    _panel.titleVisibility = NSWindowTitleHidden;
    _panel.movable = NO;
    _panel.releasedWhenClosed = NO;
    _panel.hidesOnDeactivate = NO;
    _panel.backgroundColor = AlertBackground();
    _panel.animationBehavior = NSWindowAnimationBehaviorAlertPanel;
    for (NSNumber* kind in @[ @(NSWindowCloseButton), @(NSWindowMiniaturizeButton), @(NSWindowZoomButton) ]) {
      [_panel standardWindowButton:kind.integerValue].hidden = YES;
    }
    _card = [[OAAlertCardView alloc] initWithFrame:NSMakeRect(0, 0, kWidth, 200)];
    _panel.contentView = _card;
    _panel.alert = self;
    [_panel setAccessibilitySubrole:NSAccessibilityDialogSubrole];
  }
  return self;
}

+ (NSTextField*)textFieldWithValue:(NSString*)value placeholder:(NSString*)placeholder {
  OAAlertTextField* field = [[OAAlertTextField alloc] initWithFrame:NSMakeRect(0, 0, ContentWidth(), kFieldHeight)];
  OAAlertTextFieldCell* cell = [[OAAlertTextFieldCell alloc] initTextCell:value ?: @""];
  cell.editable = YES;
  cell.selectable = YES;
  cell.scrollable = YES;
  cell.wraps = NO;
  cell.usesSingleLineMode = YES;
  cell.drawsBackground = NO;
  cell.bezeled = NO;
  cell.bordered = NO;
  cell.font = [NSFont systemFontOfSize:kMessageFontSize];
  field.cell = cell;
  field.stringValue = value ?: @"";
  field.placeholderString = placeholder ?: @"";
  field.focusRingType = NSFocusRingTypeNone;
  field.textColor = AlertTitle();
  field.wantsLayer = YES;
  return field;
}

- (NSWindow*)window {
  return _panel;
}

- (NSArray<NSButton*>*)buttons {
  return [_buttons copy];
}

- (NSButton*)suppressionButton {
  if (!_suppression) {
    _suppression = [NSButton checkboxWithTitle:@"" target:nil action:nil];
    _suppression.font = [NSFont systemFontOfSize:kMessageFontSize];
  }
  return _suppression;
}

- (NSButton*)addButtonWithTitle:(NSString*)title {
  OAAlertButton* button = [self makeButton:title];
  if (_buttons.count == 0) {
    button.keyEquivalent = @"\r";
  } else if ([CancelTitles() containsObject:title]) {
    button.keyEquivalent = @"\e";
  }
  [_buttons addObject:button];
  return button;
}

- (NSButton*)addCancelButtonWithTitle:(NSString*)title {
  OAAlertButton* button = [self makeButton:title];
  _cancellation = button;
  button.keyEquivalent = _buttons.count == 0 ? @"\r" : @"\e";
  [_buttons addObject:button];
  return button;
}

- (OAAlertButton*)makeButton:(NSString*)title {
  OAAlertButton* button = [[OAAlertButton alloc] initWithTitle:title];
  button.target = self;
  button.action = @selector(buttonPressed:);
  button.tag = NSAlertFirstButtonReturn + (NSInteger)_buttons.count;
  return button;
}

- (NSResponder*)initialFirstResponder {
  NSTextField* field = [self firstEditableFieldIn:self.accessoryView];
  if (field) return field;
  for (NSButton* button in _buttons) {
    if ([button.keyEquivalent isEqualToString:@"\r"]) return button;
  }
  return _buttons.firstObject;
}

- (NSTextField*)firstEditableFieldIn:(NSView*)view {
  if (!view) return nil;
  if ([view isKindOfClass:NSTextField.class] && ((NSTextField*)view).isEditable) return (NSTextField*)view;
  for (NSView* subview in view.subviews) {
    NSTextField* field = [self firstEditableFieldIn:subview];
    if (field) return field;
  }
  return nil;
}

- (void)prepare {
  if (_buttons.count == 0) [self addButtonWithTitle:@"OK"];
  BOOL hasEscape = NO;
  for (NSButton* button in _buttons) hasEscape |= [button.keyEquivalent isEqualToString:@"\e"];
  if (_buttons.count == 1 && !hasEscape) ((OAAlertButton*)_buttons[0]).answersEscape = YES;
  [_card configureIcon:self.icon
            symbolName:self.icon ? nil : self.symbolName
                 title:self.messageText
               message:self.informativeText
             accessory:self.accessoryView
           suppression:self.showsSuppressionButton ? self.suppressionButton : nil
               buttons:(NSArray<OAAlertButton*>*)_buttons];
  [_panel setContentSize:_card.frame.size];
  [_panel setAccessibilityLabel:self.messageText];
}

+ (NSWindow*)sheetParent {
  NSWindow* window = NSApp.keyWindow ?: NSApp.mainWindow;
  if (!window || !window.isVisible || window.isSheet || window.attachedSheet) return nil;
  return window;
}

- (void)beginSheetModalForWindow:(NSWindow*)window completionHandler:(void (^)(NSModalResponse))handler {
  [self prepare];
  _completion = [handler copy];
  _retained = self;
  __weak OAAlert* weakSelf = self;
  void (^finish)(NSModalResponse) = ^(NSModalResponse response) {
    [weakSelf finish:response];
  };
  if (!window.attachedSheet) {
    [window beginSheet:_panel completionHandler:finish];
  } else {
    [window beginCriticalSheet:_panel completionHandler:finish];
  }
  [_panel makeFirstResponder:[self initialFirstResponder]];
}

- (NSModalResponse)runModal {
  [self prepare];
  _runningModal = YES;
  NSWindow* parent = [OAAlert sheetParent];
  NSModalResponse response;
  if (parent) {
    [parent beginSheet:_panel completionHandler:nil];
    [_panel makeFirstResponder:[self initialFirstResponder]];
    response = [NSApp runModalForWindow:_panel];
    [parent endSheet:_panel returnCode:response];
  } else {
    [_panel center];
    [_panel makeKeyAndOrderFront:nil];
    [_panel makeFirstResponder:[self initialFirstResponder]];
    response = [NSApp runModalForWindow:_panel];
  }
  [_panel orderOut:nil];
  _runningModal = NO;
  return response;
}

- (void)cancel {
  NSButton* chosen = _cancellation;
  for (NSButton* button in _buttons) {
    if (!chosen && [button.keyEquivalent isEqualToString:@"\e"]) {
      chosen = button;
      break;
    }
  }
  if (!chosen) {
    for (NSButton* button in _buttons) {
      if ([CancelTitles() containsObject:button.title]) {
        chosen = button;
        break;
      }
    }
  }
  if (!chosen && _buttons.count == 1) chosen = _buttons.firstObject;
  if (chosen.enabled) [chosen performClick:nil];
}

- (void)buttonPressed:(NSButton*)sender {
  NSModalResponse response = sender.tag;
  if (_runningModal) {
    [NSApp stopModalWithCode:response];
  } else if (_panel.sheetParent) {
    [_panel.sheetParent endSheet:_panel returnCode:response];
  }
}

- (void)finish:(NSModalResponse)response {
  [_panel orderOut:nil];
  void (^handler)(NSModalResponse) = _completion;
  _completion = nil;
  _retained = nil;
  if (handler) handler(response);
}

@end
